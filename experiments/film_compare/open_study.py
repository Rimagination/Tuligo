"""A/B studies on the fixed FILM projects prepared by film_compare. Never publish experimental frames."""
from pathlib import Path
import argparse
import hashlib
import json
import statistics
import subprocess

from tuligo.engine import proof


def read(path):
    return json.loads(path.read_text(encoding='utf-8'))


def save(path, obj):
    path.write_text(json.dumps(obj, indent=2, ensure_ascii=False), encoding='utf-8')


def same(path, other):
    def digest(file):
        with file.open('rb') as stream:
            return hashlib.file_digest(stream, 'sha256').digest()
    return digest(path) == digest(other)


def render(args, project, art, flags, width, spp, names):
    opts = proof.options([str(project), '--width', str(width), '--spp', str(spp), '--rounds', '1'])
    env = proof.environment(opts)
    env.update(AEC_PBR=str(project/'bindings.json'), AEC_ART=str(art))
    cmd = [args.exe, *flags, str(width), str(spp), names[0]]
    if len(names) > 1:
        cmd.append('--session')
    stdin = ''.join(json.dumps(p.as_posix())+'\n' for p in names[1:])
    with names[0].with_suffix('.log').open('wb') as stream:
        subprocess.run(cmd, input=stdin.encode(), env=env, cwd=project,
                       stdout=stream, stderr=subprocess.STDOUT, check=True)
    return [read(p.with_suffix('.json')) for p in names]


def compare(args, k, shot, spec):
    project = args.projects/k/('T-'+shot+'0')
    root = args.out/(k+'-'+shot)
    root.mkdir(parents=True, exist_ok=True)
    width, spp = spec['width'], spec['spp']
    if args.mode == 'reference':
        art = read(project/'art.json')
        art.pop('adaptive', None)
        save(root/'fixed.json', art)
        row, = render(args, project, root/'fixed.json', [], width, 2048, [root/'high'])
        return dict(seconds=row['to_png_s'], spp=row['spp'])
    row, = render(args, project, project/'art.json', ['--study-oidn',args.oidn], width, spp, [root/'study'])
    study = row['study']
    study['reference_equal'] = same(root/'study.png', Path(spec['reference']))
    study['raw_equal'] = same(root/'study-unfiltered.png', project/'frames/0000-unfiltered.png')
    if not (study['reference_equal'] and study['raw_equal']):
        raise ValueError('Control output changed')
    study['warm_median_s'] = statistics.median(study['oidn']['passes_s'][1:])
    study['mean_spp'] = row.get('sampling', {}).get('mean_spp',spp)
    study['trace_s'] = row['gpu_pipeline_guides_trace_copy_s']
    return study


def edits(args, k):
    project = args.projects/k/'T-hero0'
    root = args.out/k
    root.mkdir(parents=True,exist_ok=True)
    art = read(project/'art.json')
    spec = read(args.projects/k/'config.json')['shots']['hero']
    audit = args.mode=='audit'
    full = args.mode=='hero'
    width,spp = (spec['width'],spec['spp']) if full else (384,8)
    if not full:
        art.pop('adaptive',None)
        art.pop('review_raw',None)
    save(root/'control.json',art)
    def revision(t):
        if not t:
            return {}
        names = ['Porcelain'] if k=='planter' else [
            side+piece for side in ('Left','Right')
            for piece in ('Seat','SeatWelt','SeatThread','Back','BackWelt','BackThread')]
        return {name:dict(scale=[1+t*0.012,1.0,1+t*0.006],offset_m=[0,0,0.002*t]) for name in names}
    sequence = [0,1] if full else [0,1,-1,0] if audit else [0,1,-1,0,0.7,-0.7,0,0.3,-0.3,0]
    modes = {'original':['--edit']}
    check = '--edit-check' if audit else '--edit'
    if not audit and not full:
        modes['no_export']=['--frames-only','--edit']
    for refit in (False,True):
        flags=['--gpu-edits']+(['--refit'] if refit else [])
        modes['refit' if refit else 'compute']=flags+([] if audit else ['--frames-only'])+[check]
    rows = {}
    if args.reverse:
        modes = dict(reversed(modes.items()))
    for tag,flags in modes.items():
        prefix = root/tag
        prefix.mkdir()
        frames = [prefix/f'f{i}' for i in range(len(sequence))]
        for t,p in zip(sequence,frames):
            save(p.with_name(p.name+'-nodes.json'), revision(t))
            save(p.with_name(p.name+'-art.json'),art)
        result = render(args,project,root/'control.json',flags,width,spp,frames)
        rows[tag]=result
    for tag,result in rows.items():
        flags=modes[tag]
        prefix=root/tag
        frames = [prefix/f'f{i}' for i in range(len(sequence))]
        for i,(p,r) in enumerate(zip(frames,result,strict=True)):
            m = r['edit']
            if i and '--gpu-edits' in flags:
                assert m['gpu_vertices']==m['vertices_written']>0
                if audit:
                    assert m['device_mesh_checked'] and m['mesh_verified']
            if '--frames-only' in flags:
                assert not p.with_suffix('.glb').exists()
            if tag!='original' and '--frames-only' not in flags:
                assert same(p.with_suffix('.glb'), root/'original'/f'f{i}.glb')
            if full and not i and tag=='original':
                assert same(p.with_suffix('.png'),Path(spec['reference']))
            r['image_equal'] = same(p.with_suffix('.png'),root/'original'/f'f{i}.png')
            if full:
                r['raw_equal'] = same(prefix/f'f{i}-unfiltered.png',root/'original'/f'f{i}-unfiltered.png')
        print(k,tag,'identical',sum(r['image_equal'] for r in result),'/',len(result),
              'median ready ms',round(statistics.median((r['model_s']+r['build_scene_s'])*1e3 for r in result[1:]),3),
              'first',round(result[0]['build_scene_s'],3),'s',flush=True)
    save(root/'runs.json',rows)
    for tag,group in rows.items():
        if not all(r['image_equal'] and r.get('raw_equal',True) for r in group):
            if tag == 'refit':
                print('REFIT FAILED IMAGE PARITY',k,root,flush=True)
            else:
                raise ValueError(f'{k}: frame mismatch, see {root}')
    return rows


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('mode', choices=['oidn', 'reference', 'audit', 'hero', 'edits'])
    p.add_argument('--reverse',action='store_true',help='run GPU variants before CPU controls')
    for arg in ['exe','projects','out','oidn']:
        p.add_argument('--'+arg, type=lambda v: Path(v).resolve(), required=arg!='oidn')
    args = p.parse_args()
    if args.mode == 'oidn' and not args.oidn:
        p.error('Pass the absolute path to a trusted OIDN 2.x library')
    results = {}
    for k in (('sofa','planter') if args.reverse else ('planter','sofa')):
        if args.mode in ('audit','edits','hero'):
            edits(args,k)
            continue
        for shot in (['macro','hero'] if args.mode=='oidn' else ['macro']):
            spec = read(args.projects/k/'config.json')['shots'][shot]
            row = compare(args,k,shot,spec)
            print(k,shot,row,flush=True)
            results[k+'-'+shot]=row
            save(args.out/(args.mode+'.json'), results)


if __name__ == '__main__':
    main()
