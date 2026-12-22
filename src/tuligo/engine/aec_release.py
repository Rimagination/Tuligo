"""Validate release binaries only. No model, image or review is cached here."""
from pathlib import Path
import hashlib
import json
import os
import platform
import subprocess
import sys
import tempfile

BUILD = ("cargo", "build", "--locked", "--release", "--bins")
SUFFIX = ".exe" if os.name == "nt" else ""


def default_target():
    source = Path(__file__).resolve().parents[2]
    if source.name == "src" and (source.parent / "pyproject.toml").is_file():
        return source.parent / "build" / "native"
    return Path.home() / ".cache/aec-studio/target"


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inputs(runtime, env):
    # The shipped crate is standalone and uses registry dependencies in Cargo.lock.
    paths = [runtime / name for name in ("Cargo.toml", "Cargo.lock", "build.rs", "depth.slang")]
    for sub in ("src", "shaders"):
        paths.extend(p for p in (runtime / sub).rglob("*") if p.is_file())
    files = {p.relative_to(runtime).as_posix(): sha(p) for p in paths if p.exists()}
    home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    cwd = Path.cwd()
    configs = [home, *(p / ".cargo" for p in (cwd, *cwd.parents))]
    settings = {str(p): sha(p) for directory in configs for p in
                (directory / "config", directory / "config.toml") if p.is_file()}
    keys = ("CARGO_PROFILE_", "CARGO_TARGET_", "CARGO_BUILD_", "CARGO_ENCODED_",
            "CARGO_UNSTABLE_", "RUST", "CC_", "CXX_")
    build_env = {k: v for k, v in env.items() if k.startswith(keys) or k in
                 ("CARGO_HOME", "PATH", "Path", "LIB", "INCLUDE", "CC", "CXX", "SDKROOT")}
    tools = [subprocess.check_output([tool, "-vV"], env=env).decode("utf8")
             for tool in ("cargo", env.get("RUSTC") or "rustc")]
    data = [1, BUILD, sys.platform, platform.machine(), files, settings, build_env, tools]
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def publish(path, data):
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(data, f, sort_keys=True)
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)


def ensure(runtime, env, check=False):
    directory = Path(env["CARGO_TARGET_DIR"]).resolve() / "release"
    stamp = directory / ".aec-release-v1.json"
    bins = [directory / (name + SUFFIX) for name in ("waterframe", "proofs")]
    command = [*BUILD, "--manifest-path", str(runtime / "Cargo.toml")]
    try:
        signature = inputs(runtime, env)
    except (OSError, subprocess.CalledProcessError, UnicodeError):
        # An unidentifiable toolchain must always go through Cargo.
        subprocess.run(command, env=env, check=True)
        return directory, {}
    try:
        saved = json.loads(stamp.read_bytes())
        same = isinstance(saved, dict) and saved.get("inputs") == signature
        expected = saved.get("binaries") if same else None
    except (OSError, ValueError):
        expected = None
    current = {p.name: sha(p) for p in bins if p.is_file()}
    if not check and len(current) == len(bins) and current == expected:
        print("AEC runtime binaries verified", file=sys.stderr)
        return directory, current

    subprocess.run(command, env=env, check=True)
    built = {p.name: sha(p) for p in bins}
    if inputs(runtime, env) != signature:
        raise RuntimeError("Runtime changed during build. Retry with stable inputs.")
    # Cargo may regard an externally modified executable as fresh. Fail closed.
    if isinstance(expected, dict):
        for name, digest in built.items():
            if name in expected and digest != expected[name] and digest == current.get(name):
                raise RuntimeError(f"Cargo did not restore {name}. Rebuild in a clean CARGO_TARGET_DIR.")
    try:
        publish(stamp, {"inputs": signature, "binaries": built})
    except OSError as error:
        print(f"Could not save release check: {error}", file=sys.stderr)
    return directory, built


def executable(directory, hashes, name):
    path = directory / (name + SUFFIX)
    if hashes and sha(path) != hashes[path.name]:
        raise RuntimeError(f"Verified binary changed before use: {path}")
    return path
