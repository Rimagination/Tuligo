"""Forward the rebuild.ps1 included in legacy Tuligo deliveries."""
import subprocess
import sys

if __name__ == "__main__":
    commands = {"start": "start", "run": "build"}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        raise SystemExit("Use tuligo start or tuligo build")
    raise SystemExit(subprocess.call(["tuligo", commands[sys.argv[1]], *sys.argv[2:]]))
