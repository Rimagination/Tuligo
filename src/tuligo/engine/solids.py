"""Optional Sculta adapter. No library linking, imports or project-supplied executables."""
from pathlib import Path
from tempfile import TemporaryDirectory
import re
import shutil
import subprocess

from .quality import fingerprint


def prepare(path, values):
    tool=shutil.which('sculta')
    if not tool:
        raise ValueError('This plan requires the optional sculta CLI')
    exe=Path(tool).resolve(strict=True)
    version=subprocess.run([exe,'--version'],capture_output=True,check=True,timeout=10)
    if path.stat().st_size>1_048_576:
        raise ValueError('Limit the Sculta source to 1 MiB')
    source=path.read_text('utf-8-sig')
    if not source.strip() or '\0' in source:
        raise ValueError('Expected a Sculta text program')

    def numeric(match):
        key=match.group(1)
        if key not in values:
            raise ValueError('Unregistered Sculta dimension: '+key)
        return str(values[key])

    script=re.sub(r'@\{([\w.-]{1,100})\}',numeric,source)
    if '@{' in script:
        raise ValueError('Malformed Sculta parameter')
    return dict(script=script,tool=dict(path=str(exe),sha256=fingerprint(exe),
                version=version.stdout.decode('utf8').strip()))


def build(recipe, root, verify):
    tool=recipe['tool']
    if fingerprint(Path(tool['path']))!=tool['sha256']:
        raise ValueError('Sculta executable changed after preflight')
    source=recipe['script'].encode('utf8')
    (root/'model.sculta').write_bytes(source)

    def run(out):
        command=[tool['path'],'eval','--strict','--scene','--unit','m','--no-fs','--out','model.glb','-']
        process=subprocess.run(command,input=source,cwd=out,capture_output=True,timeout=120)
        if process.returncode:
            detail=(process.stdout+process.stderr).decode('utf8','replace')[-800:]
            raise ValueError('Sculta evaluation failed: '+detail)
        (out/'sculta.log').write_bytes(process.stdout+process.stderr)
        return fingerprint(out/'model.glb')

    digest=run(root)
    if verify:
        with TemporaryDirectory(prefix='tuligo-solid-') as work:
            if digest!=run(Path(work)):
                raise ValueError('Sculta independent rebuild differs')
    return dict(verified=verify,tool=tool['version'],executable_sha256=tool['sha256'])
