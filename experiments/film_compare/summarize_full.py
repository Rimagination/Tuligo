"""Recheck recorded artifacts and reduce timings. This never changes an approval."""
import os
import shutil
import sys
from pathlib import Path
from statistics import median
from open_study import read, save
from tuligo.engine.production import _link
from tuligo.engine.quality import fingerprint


def samples(rows, field):
    values = [r[field] for r in rows]
    return dict(median=median(values), trials=values)


def compare(b, t):
    return dict(blender_s=b, tuligo_s=t, speedup=b['median']/t['median'])


def models(folder, cfg):
    def records(name, count):
        return [read(folder/name/f'r{i}/time.json') for i in range(1, count+1)]
    gpu, cpu, blender = records('full-gpu',7), records('full-cpu',3), records('product',3)
    for name, rows in [('full-gpu',gpu),('full-cpu',cpu)]:
        for i, r in enumerate(rows,1):
            assert fingerprint(folder/name/f'r{i}'/r['model']) == cfg['sha256']
    audits=read(folder/'model-audit.json')
    for i in range(1,4):
        a=audits[fingerprint(folder/'product'/f'r{i}/model.glb')]
        assert a['triangles']==gpu[0]['triangles'] and a['map_error']==0
        assert a['position_m'] < 2e-6 and a['uv_max'] < 1e-5 and a['normal_cos'] > .9999
    mesh=read(folder/'geometry7.json')['rounds'][1:]
    assert len(mesh)==7
    total=samples(gpu,'whole_s')
    return dict(triangles=gpu[0]['triangles'],gpu_parts=gpu[0]['gpu_parts'],
                gpu_vertices=gpu[0]['gpu_vertices'],model_sha256=cfg['sha256'],
                recipe_sha256=cfg['recipe_sha256'],blender_export_audits=list(audits),
                max_position_m=max(a['position_m'] for a in audits.values()),
                max_uv=max(a['uv_max'] for a in audits.values()),
                min_normal_cos=min(a['normal_cos'] for a in audits.values()),
                min_tangent_cos=min(p['tangent_cos_min'] for a in audits.values() for p in a['parts'].values()),
                map_error=max(a['map_error'] for a in audits.values()),
                whole=compare(samples(blender,'whole_s'),total),
                adjusted_estimate=compare(samples(blender,'without_baker_launch_or_transfer_s'),total),
                mesh=compare(samples(mesh,'geometry_s'),samples(gpu,'geometry_s')),
                blender_arrays_s=samples(mesh,'native_arrays_s'),cpu_mesh_s=samples(cpu,'geometry_s'),
                cpu_whole_s=samples(cpu,'whole_s'),device_setup_s=samples(gpu,'device_setup_s'),
                recipe_s=samples(gpu,'recipe_s'),external_process_s=samples(gpu,'process_s'))


def stills(folder, cfg, out):
    result={}
    audit=read(folder/'quality7Film.json')
    for shot, spec in cfg['shots'].items():
        times={}
        meta={}
        for mode in ('original','fresh','sharedFilm'):
            q=audit[shot][mode]
            assert len(q['metrics'])==3
            rows=[]
            for i,metric in enumerate(q['metrics']):
                prefix=folder/mode/f'{shot}{i}'
                r=read(prefix.with_suffix('.json'))
                assert not metric['issues'] and fingerprint(prefix.with_suffix('.png'))==metric['image_sha256']
                assert all(r[f]==spec[f] for f in ('spp','width','height'))
                if mode=='original':
                    assert fingerprint(Path(spec['reference']))==metric['image_sha256']
                if mode=='sharedFilm':
                    d=r['reuse']['denoise']
                    assert r['camera_sampler']=='pbrt-fast-owen-sobol' and d['input_host_upload_bytes']==0
                    assert not r['reuse']['reused_pixels'] and not r['retone']
                    meta=dict(sampler=r['camera_sampler'],mean_spp=r['sampling']['mean_spp'],
                              guide_spp=d['guide_spp'],shared_bytes=d['shared_vulkan_bytes'],
                              oidn_host_upload_bytes=d['input_host_upload_bytes'])
                rows.append(r)
            times[mode]=samples(rows,'to_png_s')
        for label in ('views','detail'):
            shutil.copyfile(folder/f'{shot}-{label}Film.png',out/f'{folder.name}-{shot}-{label}.png')
        result[shot]=dict(width=spec['width'],height=spec['height'],spp_cap=spec['spp'],crop=spec['crop'],
            original=compare(times['fresh'],times['original']),
            accelerated=compare(times['fresh'],times['sharedFilm']),execution=meta,quality=audit[shot])
    return result


def run(folder, target):
    cfg=read(folder/'config.json')
    assert cfg['approved'] and (cfg['level'], cfg['quality'])==('FILM','Q4')
    assert fingerprint(Path(cfg['source'])/'recipe.json')==cfg['recipe_sha256']
    settings=read(folder/'fresh/settings.json')
    assert settings['source_sha256']==cfg['sha256'] and not settings['persistent']
    job=_link(folder.parent.parent/('pipe-final-'+folder.name))
    record=job['record']
    assert not record['blockers'] and record['build']['verified'] and record['files']['model.glb']==cfg['sha256']
    data=stills(folder,cfg,target)
    assert data['hero']['quality']['sharedFilm']['metrics'][0]['image_sha256']==record['files']['still/000000.png']
    # Independent reviews belong to one revision. A rerun must never inherit an approval.
    review='pending'
    decision=target/(folder.name+'-decision.json')
    if decision.is_file():
        signed=read(decision)
        result=signed['result']
        assert signed['production_id']==result['production_id']==job['id']
        assert result['stage']=='final' and result['approved_level']=='FILM' and result['approved_quality']=='Q4'
        assert result['delivery_allowed'] and not result['blockers'] and not result['review_required']
        assert signed['reviewed_model_sha256']==record['files']['model.glb']
        assert signed['reviewed_still_sha256']==record['files']['still/000000.png']
        assert fingerprint(Path(result['package']))==signed['package_sha256']
        review='approved_model_and_hero'
    return dict(release=cfg['release'],level=cfg['level'],quality=cfg['quality'],blender=settings,
                pipeline_id=job['id'],pipeline_flags=record['accelerators'],review=review,
                models=models(folder,cfg),shots=data)


if __name__=='__main__':
    if not __debug__:
        raise RuntimeError('Enable validation assertions')
    root=Path(os.environ['FBC'])
    output=Path(sys.argv[1])
    output.parent.mkdir(parents=True,exist_ok=True)
    report={k:run(root/k,output.parent) for k in ('planter','sofa')}
    save(output,report)
    for key,item in report.items():
        m=item['models']
        print(key,[(f,round(m[f]['speedup'],3)) for f in ('whole','adjusted_estimate','mesh')])
        for name,v in item['shots'].items():
            print(name,[(f,round(v[f]['speedup'],3)) for f in ('original','accelerated')])
