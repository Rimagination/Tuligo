"""A single proof invocation owns the scene. Only verified deliveries survive exit."""
import json
import os
from pathlib import Path
import subprocess
import sys

from tuligo.engine.studio import digest

S = Path(__file__).resolve().parent


class Frames:
    def __init__(self, shared):
        self.shared = shared
        self.child = None
        self.scene = None
        self.last_trace = None

    def close(self):
        if self.child is not None:
            proc, self.child = self.child, None
            proc.stdin.close()
            proc.stdout.close()
            code = proc.wait()
            self.last_trace = None
            if code and sys.exc_info()[0] is None:
                raise subprocess.CalledProcessError(code, proc.args)

    def render(self, command, root, env, log, scene):
        if not self.shared:
            subprocess.run(command, cwd=root, env=env, stdout=log,
                           stderr=subprocess.STDOUT, check=True)
            return
        if scene != self.scene:
            self.close()
        while True:
            if self.child is None:
                self.child = subprocess.Popen([*command, '--session'], cwd=root, env=env,
                    stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                    encoding='utf8', errors='replace')
                self.scene = scene
            else:
                print(json.dumps(command[-1]), file=self.child.stdin, flush=True)
            for line in self.child.stdout:
                if line.rstrip() == '@@FRAME_DONE':
                    return
                if line.rstrip() == '@@RELOAD':
                    print('Scene invalidated; doing a full render', file=sys.stderr)
                    self.close()
                    break
                log.write(line)
            else:
                raise RuntimeError('Incomplete renderer response. Check the frame log.')


def dependencies(shelf, spec, root, exe):
    # Include the runtime's implicit assets as well as selected catalog entries.
    from tuligo.engine.shelf import BUILTIN, ENGINEERING
    assets = BUILTIN.parent
    paths = {BUILTIN, ENGINEERING, *(root/p for p in spec.get('catalogs', []))}
    paths.update(shelf.hashes)
    paths.update(assets / f for f in ('clean_asphalt.jpg', 'grass_ground.jpg', 'concrete_wall_004.jpg'))
    for name in ('island_tree_01', 'island_tree_02'):
        paths.update(p for p in (assets/name).rglob('*') if p.is_file())
    paths.update(S.glob('*.py'))
    paths.update((S/'runtime'/'shaders').glob('*.spv'))
    paths.update(exe/(f + ('.exe' if os.name=='nt' else '')) for f in ('waterframe','proofs'))
    return {p: shelf.hashes[p] if p in shelf.hashes else digest(p) for p in paths}


def device():
    try:
        return subprocess.check_output(['nvidia-smi', '--query-gpu=uuid,driver_version',
            '--format=csv,noheader'], stderr=subprocess.DEVNULL, timeout=5).decode().strip()
    except (OSError, subprocess.SubprocessError, UnicodeError):
        return None
