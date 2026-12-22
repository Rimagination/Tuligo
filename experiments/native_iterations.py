"""Compare two native paths on an already --verify checked static batch. Run from the checkout."""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
import time

from tuligo import __version__
from tuligo.engine import proof
from tuligo.engine.camera import PRESETS
from tuligo.engine.studio import digest, read


def compare(checked, out, legacy, repeats, serial_previews=False):
    report = read(checked/'iterations.json')
    if not report['verified'] or report['source'] != digest(checked/'Plant.glb'):
        raise ValueError('Need the verified project and its unchanged original GLB')
    files = ['.glb', '.png', '-quality.json', '-view.jpg', '-details.jpg', '-art.json', '-nodes.json']
    expected = {}
    for f in report['frames']:
        prefix = f"{f['index']:04d}"
        for tail in files:
            path = checked/'frames'/(prefix+tail)
            expected[path.name] = digest(path)
        if (expected[f['image']] != f['image_sha256'] or expected[f['model']] != f['model_sha256']
                or digest(checked/'frames'/(prefix+'-cold.png')) != f['image_sha256']):
            raise ValueError('Changed reference: '+prefix)
    out.mkdir(parents=True, exist_ok=False)
    width, spp = [str(report['frames'][0]['timing'][k]) for k in ('width','spp')]
    gpu = subprocess.check_output(['nvidia-smi','--query-gpu=name,driver_version','--format=csv,noheader']).decode().strip()
    args = ['--width', width, '--spp', spp, '--shot', str(checked/'shot.json'), '--art', str(checked/'art.json')]
    # Reproduce the original order of keys as well as the parameter values.
    art = read(checked/'art.json')
    preset = next(k for k,v in PRESETS.items() if list({**v, **art}) == list(art))
    args += ['--preset', preset]
    if serial_previews:
        args.append('--serial-previews')
    if not (checked/'context.json').is_file():
        args.append('--no-floor')
    runs = []
    old = []
    if legacy:
        # Compare the actual released shader host on exactly the same exported models.
        # The old host does not author edits. Keep it out of the end-to-end ratio.
        if digest(legacy) != read(legacy.parent/'.aec-release-v1.json')['binaries'][legacy.name]:
            raise ValueError('Legacy program has changed')
        env = proof.environment(proof.options([str(checked)]))
        if (checked/'bindings.json').is_file():
            env['AEC_PBR'] = str(checked/'bindings.json')
        for f in report['frames']:
            name = f"{f['index']:04d}"
            prefix = out/('legacy-'+name)
            env.update(AEC_MODEL=str(checked/'frames'/f['model']), AEC_ART=str(checked/'frames'/(name+'-art.json')))
            with prefix.with_suffix('.log').open('xb') as log:
                subprocess.run([legacy,width,spp,prefix],env=env,cwd=checked,stdout=log,stderr=subprocess.STDOUT,check=True)
            if digest(prefix.with_suffix('.png')) != f['image_sha256']:
                raise ValueError('Legacy render mismatch: '+name)
            old.append(read(prefix.with_suffix('.json'))['to_png_s'])
        print('Legacy PNGs match',old,flush=True)

    for i in range(repeats):
        for mode in (['full','resident'] if i%2==0 else ['resident','full']):
            label=mode+str(i+1)
            dest = out/label
            cmd = [sys.executable, '-m', 'tuligo', 'iterate', str(checked/'Plant.glb'),
                   str(checked/'edits.json'), str(dest), *args, '--json']
            if mode=='full':
                cmd.append('--full-recompute')
            start = time.perf_counter()
            proc = subprocess.run(cmd, capture_output=True)
            wall = time.perf_counter()-start
            (out/(label+'.log')).write_bytes(proc.stdout+b'\n'+proc.stderr)
            proc.check_returncode()
            data = read(dest/'iterations.json')
            if (data['full_recompute'] != (mode=='full') or len(data['frames']) != len(report['frames'])
                    or data['pipelined_previews'] != (mode=='resident' and not serial_previews)):
                raise ValueError('Incomplete batch: '+label)
            for file,sha in expected.items():
                if digest(dest/'frames'/file) != sha:
                    raise ValueError('Unequal output, no speed claim: '+label+'/'+file)
            for frame in data['frames']:
                t = frame['timing']
                if (t['edit']['resident'] != (mode=='resident' and frame['index']>0)
                        or t['spp']!=int(spp) or t['width']!=int(width)
                        or t['height'] != report['frames'][frame['index']]['timing']['height']):
                    raise ValueError('Unexpected render settings: '+label)
            runs.append(dict(mode=mode,label=label,wall_s=wall,batch_s=data['batch_s'],frames=data['frames']))
            print(label,round(wall,3),flush=True)
    def summary(metric):
        a,b=[median(metric(r) for r in runs if r['mode']==m) for m in ('full','resident')]
        return dict(full_s=a,resident_s=b,speedup=a/b if b else None)
    per_frame=[]
    for i in range(len(report['frames'])):
        def timing(run):
            return run['frames'][i]['timing']
        per_frame.append(dict(index=i, to_png=summary(lambda r: timing(r)['to_png_s']),
                              mesh_and_transform=summary(lambda r: timing(r)['edit']['transform_s']+
                                                         timing(r)['edit'].get('mesh_cpu_s',0.)),
                              render=summary(lambda r: timing(r)['image_phase_s']),
                              with_preview=summary(lambda r: r['frames'][i]['elapsed_s'])))
    result=dict(version=__version__, hardware=gpu, checked=str(checked), source=report['source'],
                repeats=repeats, width=int(width), height=report['frames'][0]['timing']['height'],spp=int(spp),
                scope='Wall includes CLI start, camera preparation, edits, GLBs, tracing, PNGs, preview and measurement. Prebuilt. Independent parity checks and legacy replays not timed. No Blender comparison.',
                serial_previews=serial_previews,
                legacy_equal_images=len(old), legacy_to_png_s=old, exact_files_per_run=len(expected),
                wall=summary(lambda r:r['wall_s']), batch=summary(lambda r:r['batch_s']),
                to_png=summary(lambda r:sum(f['timing']['to_png_s'] for f in r['frames'])),
                per_frame=per_frame, runs=[{k:v for k,v in r.items() if k!='frames'} for r in runs])
    (out/'benchmark.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf8')
    print(result['wall'],result['to_png'], flush=True)


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('checked',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--legacy',type=Path,help='Trusted waterframe executable from the dev.17 baseline with its release stamp')
    parser.add_argument('--repeats',type=int,default=3)
    parser.add_argument('--serial-previews',action='store_true',help='Use the same serial checks in both modes')
    a=parser.parse_args()
    if a.repeats<1:
        parser.error('--repeats must be positive')
    compare(a.checked.resolve(),a.output.resolve(),a.legacy.resolve() if a.legacy else None,
            a.repeats, a.serial_previews)
