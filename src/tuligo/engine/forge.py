"""A native geometry/material batch, with an optional independent cold rebuild."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from . import aec_release
from .camera import read, save
from .studio import digest


def executable():
    env = dict(os.environ, CARGO_NET_OFFLINE='true')
    env.setdefault('CARGO_TARGET_DIR', str(aec_release.default_target()))
    env.setdefault('CARGO_BUILD_JOBS', '1')
    program = aec_release.ensure(Path(__file__).parent/'runtime', env)
    return aec_release.executable(*program, 'waterframe'), env


def compile_native(*, stacks=None, segments=None):
    renderer, env = executable()
    payload = json.dumps(dict(stacks=stacks or {}, segments=segments or []), allow_nan=False)
    result = subprocess.run([renderer, '--pipeline'], env=env, input=payload.encode(),
                            capture_output=True, timeout=30)
    if result.returncode:
        raise ValueError(result.stderr.decode('utf8', 'replace')[-600:])
    return json.loads(result.stdout)


def forge(recipe, folder, *, verify=False, gpu_mesh=False):
    source = read(recipe)
    root = Path(folder).resolve()
    root.mkdir(parents=True, exist_ok=False)
    save(root/'input.json', source)
    renderer, env = executable()

    def build(spec, out, gpu=False):
        with (out/'compute.log').open('xb') as log:
            p = subprocess.run([renderer, '--forge-gpu' if gpu else '--forge', spec, out], cwd=out, env=env,
                               stdout=log, stderr=subprocess.STDOUT)
        if p.returncode:
            text = (out/'compute.log').read_text('utf8', errors='replace')
            raise ValueError(f'Native modeling failed in {out} ({p.returncode})\n{text[-600:]}')
        return read(out/'native.json')

    start = time.perf_counter()
    data = build(root/'input.json', root, gpu_mesh)
    elapsed = time.perf_counter()-start
    for i, row in enumerate(data['frames']):
        row['sha256'] = digest(root/row['model'])
        if verify:
            with tempfile.TemporaryDirectory(prefix='tuligo-forge-') as scratch:
                path = Path(scratch)
                independent = build(root/f'recipe-{i:04}.json', path)
                cold = independent['frames'][0]
                if row['sha256'] != digest(path/cold['model']):
                    raise ValueError(f'GLB mismatch with independent rebuild of revision {i}')
                row['cold_s'] = cold['total_s']
    data.update(verified=verify, process_s=elapsed, delivery_allowed=False,
                visual_review_required=True, reconstruction_verified=False)
    save(root/'report.json', data)
    return dict(folder=str(root), report=str(root/'report.json'), frames=len(data['frames']),
                verified=verify, process_s=elapsed, delivery_allowed=False)
