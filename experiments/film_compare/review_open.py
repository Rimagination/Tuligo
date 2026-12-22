"""Condense and check the exported measurement files. No model rating is awarded here."""
import argparse
import hashlib
from pathlib import Path
from statistics import median

import cv2
import numpy as np

from open_study import read, save


def png(p):
    a = cv2.imread(str(p), cv2.IMREAD_UNCHANGED)
    if a is None or a.dtype != np.uint16 or a.shape[2] != 3:
        raise ValueError(p)
    return a


def errors(path, ref):
    a = png(path)
    assert a.shape == ref.shape
    diff = np.abs(a.astype(np.int32)-ref)
    return dict(changed_pixels=int(np.count_nonzero(diff.max(axis=2))), pixels=int(diff.shape[0]*diff.shape[1]),
                max_16bit=int(diff.max()), mae_255=float(np.mean(diff)/257.),
                rmse_255=float(np.sqrt(np.mean(np.square(diff, dtype=np.float64)))/257.))


def clean(root,k):
    result = {}
    for shot in ['hero','macro']:
        p = root/(k+'-'+shot)
        row = read(p/'study.json')
        s = row['study']
        o = s['oidn']
        assert o['device']=='CUDA'
        warm = median(o['passes_s'][1:])
        r = dict(width=row['width'],height=row['height'],spp=row['spp'], trace_s=row['gpu_pipeline_guides_trace_copy_s'],
                 native_s=s['native_denoise_s'],oidn=o,warm_s=warm,ratio=s['native_denoise_s']/warm,
                 original_equal=read(root/'oidn.json')[k+'-'+shot]['reference_equal'],
                 raw_equal=read(root/'oidn.json')[k+'-'+shot]['raw_equal'])
        assert r['original_equal'] and r['raw_equal']
        if shot=='macro':
            assert read(p/'high.json')['spp']==2048
            ref = png(p/'high-unfiltered.png')
            r['vs_2048_raw'] = {t:errors(p/(t+'.png'),ref) for t in ('study-unfiltered','study','study-oidn')}
        result[shot]=r
    return result


def stages(r):
    e = r['edit']
    return dict(vertices=e['vertices_written'], mesh_ms=1000*(e['mesh_cpu_s']+e['patch_gpu_s']),
                export_ms=1000*e['export_s'], ready_ms=1000*(r['model_s']+r['build_scene_s']),
                trace_ms=1000*r['gpu_pipeline_guides_trace_copy_s'], png_ms=1000*r['to_png_s'])


def summarize(root,k,runs):
    all_runs = [read(root/t/k/'runs.json') for t in runs]
    check = read(root/'checked'/k/'runs.json')
    hero = read(root/'hero'/k/'runs.json')
    result = {}
    for tag in all_runs[0]:
        groups = [r[tag] for r in all_runs]
        data = [stages(r) for group in groups for r in group[1:]]
        assert all(r['image_equal'] for group in groups for r in group)
        assert all(r['edit']['resident'] for group in groups for r in group[1:])
        if tag in ('compute','refit'):
            assert all(r['edit']['gpu_vertices']==r['edit']['vertices_written']>0 for group in groups for r in group[1:])
            assert all(r['edit']['device_mesh_checked'] and r['edit']['mesh_verified'] for r in check[tag][1:])
        row = dict(medians={key:median(r[key] for r in data) for key in data[0]},
                   source_bytes=groups[0][0]['edit'].get('source_bytes',0),
                   startup_ready_s=[r[0]['model_s']+r[0]['build_scene_s'] for r in groups],
                   warm_per_run=[list(map(stages,g[1:])) for g in groups],
                   image_matches=sum(r['image_equal'] for group in groups for r in group))
        if tag in hero:
            assert all(r['image_equal'] for r in check[tag])
            row['checked_images']=len(check[tag])
            row['hero']=[]
            for i,r in enumerate(hero[tag]):
                frame = dict(width=r['width'], height=r['height'], spp=r['spp'], image_equal=r['image_equal'],
                             raw_equal=r['raw_equal'], to_png_s=r['to_png_s'],trace_s=r['gpu_pipeline_guides_trace_copy_s'])
                if i:
                    frame['edited']=stages(r)
                if not (r['image_equal'] and r['raw_equal']):
                    assert tag=='refit'
                    p=root/'hero'/k
                    frame['vs_original']=errors(p/tag/f'f{i}.png',png(p/'original'/f'f{i}.png'))
                row['hero'].append(frame)
        result[tag]=row
    return result


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('geometry',type=Path)
    p.add_argument('denoise',type=Path)
    p.add_argument('output',type=Path)
    p.add_argument('--runs',nargs='+',default=['timed1','timed2','timed3'])
    args=p.parse_args()
    rows={'runs':args.runs,'shader_sha256':hashlib.sha256(
        (Path(__file__).resolve().parents[2]/'src/tuligo/engine/runtime/shaders/deform.spv').read_bytes()).hexdigest()}
    for k in ('planter','sofa'):
        geom=summarize(args.geometry,k,args.runs)
        denoise=clean(args.denoise,k)
        rows[k]=dict(geometry=geom,denoise=denoise)
        for tag,g in geom.items():
            print(k,tag,{t:round(v,3) for t,v in g['medians'].items()},'extra bytes',g['source_bytes'])
            for f in g.get('hero',[]):
                print('  hero',round(f['to_png_s'],3),f['image_equal'],f['raw_equal'],f.get('vs_original',''))
        for shot,d in denoise.items():
            print(k,shot,'denoise native/cold/warm',*[round(v,4) for v in (d['native_s'],d['oidn']['cold_s'],d['warm_s'])])
    args.output.parent.mkdir(exist_ok=True,parents=True)
    save(args.output,rows)


if __name__=='__main__':
    main()
