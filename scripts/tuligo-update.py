"""Install and refresh Tuligo's local Agent Skill or a client-specific package."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from zipfile import BadZipFile, ZipFile

REPO = "Rimagination/Tuligo"
RELEASES = f"https://github.com/{REPO}/releases"
LIMIT = 2 * 1024 * 1024
MARKER = ".tuligo-install.json"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def version(value):
    require(isinstance(value, str) and re.fullmatch(r"\d{1,6}\.\d{1,6}\.\d{1,6}", value),
            "Expected a stable numeric Tuligo version")
    return tuple(map(int, value.split(".")))


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "Tuligo-plugin-updater/1"})
    with urllib.request.urlopen(request, timeout=25) as response:
        require(response.geturl().startswith("https://"), "Insecure redirect")
        data = response.read(LIMIT + 1)
        require(len(data) <= LIMIT, "Update exceeds the plugin size limit")
        return data


def digest(data):
    return hashlib.sha256(data).hexdigest()


def published(kind):
    # GitHub's latest release alias avoids rate limits on the anonymous API.
    # Pin the subsequent download to the version in this exact checksum file.
    sums = fetch(f"{RELEASES}/latest/download/SHA256SUMS.txt").decode("utf8")
    found = re.findall(rf"^([0-9a-f]{{64}})  tuligo-{kind}-([0-9.]+)\.zip\r?$", sums, re.M)
    require(len(found) == 1, f"Expected one stable {kind} package in SHA256SUMS.txt")
    checksum, number = found[0]
    version(number)
    return number, checksum


def bundle(kind, number, checksum):
    data = fetch(f"{RELEASES}/download/v{number}/tuligo-{kind}-{number}.zip")
    require(digest(data) == checksum, "Release SHA-256 mismatch")
    prefix = "" if kind == "skill" else "skills/tuligo/"
    manifests = set() if not prefix else {f".{kind}-plugin/plugin.json"}
    if kind == "codex":
        manifests.add("plugin.json")
    files = {}
    with ZipFile(io.BytesIO(data)) as archive:
        require(len(archive.infolist()) <= 100 and sum(x.file_size for x in archive.infolist()) <= LIMIT,
                "Unexpected archive size")
        for item in archive.infolist():
            if item.is_dir():
                continue
            path = item.filename
            skill = path.removeprefix(prefix)
            allowed = skill in ("SKILL.md", "agents/openai.yaml") or re.fullmatch(
                r"references/[a-z0-9_-]+\.md", skill)
            require(path in manifests or (path.startswith(prefix) and allowed),
                    f"Unexpected plugin file {path!r}")
            require(path not in files and (item.external_attr >> 28) != 10, "Duplicate or linked file")
            files[path] = archive.read(item)
    for path in manifests:
        info = json.loads(files[path])
        require(info["name"] == "tuligo" and info["version"] == number, "Wrong plugin or version")
    doc = files[prefix + "SKILL.md"].decode("utf8").splitlines()
    require(doc[0] == "---" and "name: tuligo" in doc[1:doc.index("---", 1)], "Wrong skill")
    return files


def linked(path):
    # Includes Windows junctions, even on Python 3.11.
    return path.is_symlink() or (path.exists() and getattr(path.lstat(), "st_file_attributes", 0) & 1024)


def inventory(root):
    hashes = {}
    for path in root.rglob("*"):
        require(not linked(path), "Refusing to update linked files")
        if path.is_dir() or path == root / MARKER:
            continue
        require(path.is_file() and path.stat().st_size <= LIMIT, "Unexpected local file")
        hashes[path.relative_to(root).as_posix()] = digest(path.read_bytes())
    return hashes


def installed(root, kind):
    require(not linked(root), "Use the real installation directory, not a link")
    if not root.exists() or (root.is_dir() and not any(root.iterdir())):
        return None
    marker = root / MARKER
    require(marker.is_file() and not linked(marker),
            "Unmanaged directory. Install in a new folder and point your agent there.")
    state = json.loads(marker.read_bytes())
    require(state["kind"] == kind and state["files"] == inventory(root),
            "Installation type changed or local edits detected. Original files were kept.")
    version(state["version"])
    return state["version"]


def deploy(root, kind, number, files, current):
    root.parent.mkdir(parents=True, exist_ok=True)
    # Keep both renames on one volume. A recoverable backup survives an interrupted swap.
    work = Path(tempfile.mkdtemp(prefix=".tuligo-stage-", dir=root.parent))
    old = work / "previous"
    new = work / "next"
    try:
        for name, data in files.items():
            path = new / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(data)
        state = {"version": number, "kind": kind, "files": {k: digest(v) for k, v in files.items()}}
        (new / MARKER).write_text(json.dumps(state, sort_keys=True), encoding="utf8")
        require(installed(new, kind) == number and installed(root, kind) == current,
                "Installation changed during update")
        if root.exists():
            root.rename(old)
        try:
            new.rename(root)
        except OSError:
            if old.exists() and not root.exists():
                old.rename(root)
            raise
    finally:
        if not old.exists() or not new.exists():
            shutil.rmtree(work)


def sync(root, kind, check=False):
    current = installed(root, kind)
    latest, checksum = published(kind)
    newer = version(latest) > (version(current) if current else (0, 0, 0))
    status = "available" if newer else "current"
    if newer and not check:
        files = bundle(kind, latest, checksum)
        deploy(root, kind, latest, files, current)
        status = "installed"
        current = latest
    return {"status": status, "installed": current, "latest": latest}


def schedule(root, kind, enable):
    # Only an explicit enable registers a job. Its code is a copy of this local
    # updater. Release archives supply data files, never an executable updater.
    key = digest(os.fsencode(os.path.normcase(str(root))))[:20]
    task = "Tuligo-" + key
    script = Path.home() / ".tuligo" / "updaters" / (key + ".py")
    if enable:
        script.parent.mkdir(parents=True, exist_ok=True)
        if Path(__file__).resolve() != script.resolve():
            with tempfile.NamedTemporaryFile(dir=script.parent, delete=False) as handle:
                handle.write(Path(__file__).read_bytes())
            os.replace(handle.name, script)
    cmd = [sys.executable, "-I", str(script), "sync", "--kind", kind, "--target", str(root)]
    if os.name == "nt":
        tool = Path(os.environ["SystemRoot"]) / "System32/schtasks.exe"
        if enable:
            pythonw = Path(sys.executable).with_name("pythonw.exe")
            if pythonw.is_file():
                cmd[0] = str(pythonw)
            args = ["/Create", "/TN", task, "/SC", "DAILY", "/ST", "12:30",
                    "/RL", "LIMITED", "/TR", subprocess.list2cmdline(cmd), "/F"]
        else:
            args = ["/Delete", "/TN", task, "/F"]
        subprocess.run([tool, *args], check=True, stdout=subprocess.PIPE)
    else:
        env = dict(os.environ, LC_ALL="C")
        old = subprocess.run(["crontab", "-l"], capture_output=True, env=env)
        require(old.returncode == 0 or (old.returncode == 1 and not old.stdout and
                b"no crontab for" in old.stderr.lower()), "Unable to read user crontab")
        line = shlex.join(cmd)
        require(not any(c in line for c in "\r\n%"), "Unsupported cron path")
        mark = b" # " + task.encode()
        entries = [s for s in old.stdout.splitlines() if not s.endswith(mark)]
        if enable:
            entries.append(b"30 12 * * * " + os.fsencode(line) + mark)
        if entries != old.stdout.splitlines():
            subprocess.run(["crontab", "-"], input=b"".join(s + b"\n" for s in entries),
                           env=env, check=True)
    return task


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "sync", "enable", "disable"],
                        help="Check, sync once, enable daily updates, or stop daily updates")
    parser.add_argument("--kind", choices=["skill", "codex", "qoder"], default="skill")
    parser.add_argument("--target", type=Path, help="Managed directory, including the tuligo leaf")
    args = parser.parse_args()
    if args.kind != "skill" and not args.target:
        parser.error("Supply --target for a client-specific plugin directory")
    root = Path(os.path.abspath((args.target or Path.home() / ".agents/skills/tuligo").expanduser()))
    result = {"target": str(root), "kind": args.kind}
    try:
        if args.action != "disable":
            result.update(sync(root, args.kind, check=args.action == "check"))
        if args.action in ("enable", "disable"):
            result["task"] = schedule(root, args.kind, args.action == "enable")
            result["daily"] = args.action == "enable"
    except (OSError, ValueError, KeyError, TypeError, IndexError, BadZipFile, RuntimeError,
            subprocess.CalledProcessError) as error:
        print(json.dumps(dict(result, ok=False, error=str(error))))
        return 1
    print(json.dumps(dict(result, ok=True)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
