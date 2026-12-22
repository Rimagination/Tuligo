"""Build a model without a GPU. Check the resulting GLB before admitting it to a scene."""
from pathlib import Path
import shutil
import subprocess
import sys
from types import SimpleNamespace
import tempfile
import uuid

from tuligo.engine import aec_release
from tuligo.engine import cycle
from tuligo.engine.delivery import check_files, install, snapshot, write
from tuligo.engine.studio import digest, read, signature

S = Path(__file__).resolve().parent


def audit_inputs(root, sources):
    rules, lock = root/'checks.json', root/'contract.lock.json'
    sealed = read(lock)
    cycle.verify_lock(sealed, rules, sources)
    paths = [rules, lock, S/'cycle.py', S/'inspect_scene.py', S/'coverage.py', S/'glb.py', S/'engineering.py']
    if sources:
        paths.extend(sources/name for name in sealed['inputs'])
    return snapshot(paths)


def audit(root, model, output, label, key, memo):
    if key in memo:
        output.write_bytes(memo[key])
    else:
        cycle.check(SimpleNamespace(rules=root/'checks.json', lock=root/'contract.lock.json',
                                    scene=model, report=output, inputs=None))
    result = read(output)
    counts = result['summary']['counts']
    if (result['scene_sha256'] != digest(model) or
            result['contract_sha256'] != digest(root/'checks.json') or
            counts['mismatch'] or counts['unmeasured'] or result['missing'] or
            result['summary'].get('coverage',{}).get('required_gaps')):
        rejected = root/'cache'/f'rejected-{label}-{uuid.uuid4().hex[:8]}.json'
        shutil.copyfile(output, rejected)
        raise RuntimeError(f'Engineering gate rejected the model before rendering. {rejected}')
    memo[key] = output.read_bytes()
    return [r['id'] for r in result['rules'] if r['state']=='review']


def prepare(root, spec, args, env, program, stage, label, memo):
    model = root/'Plant.glb'
    source = root/spec['sculta'] if spec.get('sculta') else None
    manifest = root/'cache'/'source.json'
    files = audit_inputs(root, args.sources) if args.audit else {}
    if source:
        files.update(snapshot([source]))
    if args.rebuild:
        if source or not isinstance(spec.get('engineering'), dict):
            raise ValueError('Rebuild requires a batch manifest without a single Sculta source')
        if model.exists():
            raise FileExistsError('Rebuild in a new project revision')
        base = args.inputs or root/'inputs'
        env['PLANT'] = str(base)
        parts = base/'sculta'
        files.update(snapshot([base/'Plant.glb', parts/'index.json', *parts.glob('*.sculta')]))
    elif source and model.exists():
        if read(manifest) != dict(source=digest(source), model=digest(model)):
            raise FileExistsError('Use a new project revision for a changed source or model')
        files[str(manifest)] = digest(manifest)
    elif not source and not model.is_file():
        raise FileNotFoundError(model)
    shot = root/'shot.json'
    if shot.is_file():
        files[str(shot)] = digest(shot)
        if read(shot) != spec:
            raise ValueError('Camera changed before assembly')

    with tempfile.TemporaryDirectory(dir=root/'cache') as work:
        build = Path(work)
        created = []
        current = model
        if args.rebuild:
            current = build/'Plant.glb'
            shutil.copyfile(shot, build/'shot.json')
            subprocess.run([aec_release.executable(*program, 'waterframe'), '--assemble'],
                           cwd=build, env=env, check=True, stdout=sys.__stderr__)
            created.append((build/'cache'/'engineering.json', root/'cache'/'engineering.json'))
            target = root/'cache'/'parts'
            target.mkdir(exist_ok=True)
            created.extend((p, target/p.name) for p in (build/'cache'/'parts').glob('*.glb'))
        elif source and not model.exists():
            if manifest.exists():
                raise FileExistsError('Use a fresh revision')
            current = build/'Plant.glb'
            subprocess.run(['sculta','eval','--scene','--out',current,source],
                           cwd=root, env=env, check=True, stdout=sys.__stderr__)
            write(build/'source.json',dict(source=digest(source), model=digest(current)))
            created.append((build/'source.json', manifest))

        model_id = digest(current)
        audit_key, pending = None, []
        if args.audit:
            audit_key = signature([model_id, files[str(root/'checks.json')],
                        files[str(root/'contract.lock.json')], files[str(S/'inspect_scene.py')],
                        files[str(S/'cycle.py')], files[str(S/'glb.py')], files[str(S/'coverage.py')]])
            pending = audit(root,current,stage/(label+'-audit.json'),label,audit_key,memo)
        check_files(files)
        if digest(current) != model_id:
            raise ValueError('Model changed during preflight')
        if created:
            install([*created, (current, model)])
            if source:
                files[str(manifest)] = digest(manifest)
    files[str(model)] = model_id
    return files, model_id, audit_key, pending

