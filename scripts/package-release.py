"""Package a clean Windows x64 checkout after building and testing the native CLI."""
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]


def pack(output, root, files):
    with ZipFile(output, "x", compression=ZIP_DEFLATED) as archive:
        for path in sorted(files):
            if path.is_file():
                archive.write(path, path.relative_to(root))


def main():
    if sys.platform != "win32":
        raise SystemExit("Run on Windows with a tested x64 native build")
    if subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
        raise SystemExit("Commit or set aside pending changes before packaging")
    version = tomllib.loads((ROOT / "pyproject.toml").read_text("utf8"))["project"]["version"]
    exe = ROOT / "dist/native/tuligo-native.exe"
    doctor = json.loads(subprocess.check_output([exe, "doctor", "--brief"]))
    if not doctor["ok"] or doctor["version"] != version:
        raise SystemExit("Rebuild the native CLI for this release")
    dest = ROOT / "dist" / f"release-{version}"
    if dest.exists():
        raise SystemExit(f"Release directory already exists: {dest}")
    # Archive only committed content. Build the wheel from a fresh extraction,
    # so local caches and stale setuptools build products cannot leak in.
    with tempfile.TemporaryDirectory(dir=ROOT / "build") as name:
        work = Path(name)
        out = work / dest.name
        out.mkdir()
        source = out / f"Tuligo-{version}-source.zip"
        subprocess.run(["git", "archive", "--format=zip", "--prefix=Tuligo/",
                        "-o", source, "HEAD"], cwd=ROOT, check=True)
        with ZipFile(source) as archive:
            archive.extractall(work)
        src = work / "Tuligo"
        plugin = src / "plugins/tuligo"
        skill = plugin / "skills/tuligo"
        pack(out / f"tuligo-skill-{version}.zip", skill, skill.rglob("*"))
        shutil.copyfile(src / "scripts/tuligo-update.py", out / "tuligo-update.py")
        for client in ("codex", "qoder"):
            files = [plugin / f".{client}-plugin/plugin.json", *(plugin / "skills").rglob("*")]
            if client == "codex":
                files.append(plugin / "plugin.json")
            pack(out / f"tuligo-{client}-{version}.zip", plugin, files)

        guides = src / "docs/guides"
        lamp = src / "examples/lamp"
        with ZipFile(out / f"Tuligo-Native-{version}-win64.zip", "x", ZIP_DEFLATED) as archive:
            for path in (exe, src / "LICENSE", src / "NOTICE", src / "THIRD_PARTY.md",
                         guides / "agent.md", guides / "oidn-standalone.md",
                         *sorted(guides.glob("native*.md"))):
                archive.write(path, path.name)
            for case in ("model", "rules", "expected", "art", "shot"):
                path = lamp / f"{case}.json"
                archive.write(path, path.relative_to(src))
            for item in ("tree/seasons.json", "human/model.json", "human/grip.json"):
                archive.write(src / "examples" / item, f"examples/{item}")

        subprocess.run([sys.executable, "-m", "pip", "wheel", "--no-deps", "--no-index",
                        "--no-build-isolation", "--wheel-dir", out, "."], cwd=src, check=True)
        wheel = out / f"tuligo-{version}-py3-none-any.whl"
        with ZipFile(wheel) as archive:
            archive.getinfo("tuligo/engine/runtime/src/native/guide.json")
        sums = []
        for file in sorted(out.iterdir()):
            if file.suffix in (".zip", ".whl"):
                with ZipFile(file) as archive:
                    bad = archive.testzip()
                    if bad:
                        raise SystemExit(f"Damaged member in {file.name}: {bad}")
            with file.open("rb") as stream:
                sums.append(f"{hashlib.file_digest(stream, 'sha256').hexdigest()}  {file.name}\n")
        (out / "SHA256SUMS.txt").write_text("".join(sums), encoding="utf8", newline="\n")
        out.rename(dest)
    print(dest)


if __name__ == "__main__":
    main()
