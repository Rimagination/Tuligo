"""Join raw logs only after both engines have completed. All times in seconds."""
import json,re,os,platform,sys,subprocess
from pathlib import Path
from statistics import median
import numpy as np
from PIL import Image
from tuligo.engine.camera import read,save
from tuligo.engine.diagnose import frame_metrics,frame_issues
from tuligo.engine.quality import fingerprint

root=Path(os.environ['FBC'])
mode=sys.argv[1]
def elapsed(value):
    m,s=value.split(':')
    return int(m)*60+float(s)

def cycles_times():
    log=(root/(mode+'.log')).read_text('utf-8-sig',errors='replace')
    if re.search('error:|illegal address|out of memory|denoiser.*fail|failed to|traceback',log,re.I):
        raise ValueError('Cycles reported an error')
    records={}
    ready=None
    for line in log.splitlines():
        m=re.search(r'Time:(\d+:\d+\.\d+).*ViewLayer \| Finished$',line.strip())
        if m: ready=elapsed(m[1])
        if line.startswith('MEASURE '):
            _,item,tag,wall=line.split()
            assert ready and 0<ready<float(wall)
            if tag!='warmup':
                records[item,tag]=ready
            ready=None
    assert len(records)==12
    return records

def stats(values):
    return dict(rounds=values,median=median(values),minimum=min(values),maximum=max(values))
def compare(native,other):
    return dict(tuligo=stats(native),blender=stats(other),ratio=median(other)/median(native))
def timer(rows,k):
    return [r[k] for r in rows]

def model(folder,cfg):
    geo=read(folder/'geom_final.json')
    parts=geo['check']
    assert all(row['indices_equal'] for row in parts.values())
    check=dict(part_count=len(parts),triangles=sum(row['triangles'] for row in parts.values()),
               vertices=sum(row['vertices'] for row in parts.values()),indices_equal=True,
               max_position_error_m=max(row['position_max_m'] for row in parts.values()),
               max_uv_error=max(row['bpy_uv_max'] for row in parts.values()),
               min_normal_dot=min(row['bpy_normal_cos_min'] for row in parts.values()))
    assert check['max_position_error_m']<1e-5 and check['max_uv_error']<1e-5 and check['min_normal_dot']>.999
    t=[read(folder/('build'+str(i))/'bench.json') for i in range(1,8)]
    assert all(x['sha256']==cfg['sha256'] and x['triangles']==check['triangles'] for x in t)
    b=geo['rounds'][1:]
    assert len(b)==7
    return dict(parity=check,source=cfg['sha256'],recipe=cfg['recipe_sha256'],
           native_mesh=compare(timer(t,'geometry_s'),timer(b,'geometry_s')),
           arrays_only=compare(timer(t,'geometry_s'),timer(b,'native_arrays_s')),
           blender_scene_insertion=stats(timer(b,'bpy_mesh_s')),
           tuligo_with_gpu_materials_and_glb=stats(timer(t,'total_s')),
           tuligo_glb_export=stats(timer(t,'glb_export_s')),by_part=parts)

def images(folder,shot,cfg):
    source=folder/'direct'
    dest=folder/mode
    check=read(dest/'review.json')[shot]
    assert all(not v['issues'] and v['denoise_mean']>0 for v in check.values())
    completed=[]
    for i in range(3):
        tag=shot+str(i)
        info=read(source/(tag+'.json'))
        confirmation=read(source/(tag+'.check.json'))
        assert confirmation['source_identical'] and confirmation['raw_identical']
        assert info['spp']==cfg['spp'] and not info['retone'] and info['reuse']['reused_pixels']==0
        text=(source/(tag+'.log')).read_text(encoding='utf8',errors='replace')
        denoise=float(re.search(r'Denoise ([\d.]+)s',text)[1])
        native=info['model_s']+info['build_scene_s']+info['gpu_pipeline_guides_trace_copy_s']+denoise
        raw=dest/(tag+'-raw-0001.png')
        image=dest/(tag+'.png')
        br=read(dest/(tag+'.json'))
        assert br['spp']==cfg['spp'] and br['adaptive']
        for path in (raw,image,source/(tag+'.png'),source/(tag+'-unfiltered.png')):
            with path.open('rb') as f:assert f.read(25)[24]==16
            with Image.open(path) as im:assert im.size==(cfg['width'],cfg['height'])
        metrics=frame_metrics(image)
        assert not frame_issues(metrics,{})
        assert metrics['image_sha256']!=fingerprint(raw)
        if i==0:
            assert metrics['image_sha256']==check['Blender']['image_sha256']
            assert fingerprint(source/(tag+'.png'))==check['Tuligo']['image_sha256']
        completed.append(dict(tuligo_engine=native,blender_engine=cycles[folder.name,tag],
                  tuligo_png=info['to_png_s'],blender_png=br['wall_s'],tuligo_cli=confirmation['wall_s'],
                  tuligo_trace=info['gpu_pipeline_guides_trace_copy_s'],tuligo_denoise=denoise,
                  tuligo_mean_spp=info.get('sampling',{}).get('mean_spp',info['spp']),
                  tuligo_matches_approved=True,tuligo_raw_matches=True,
                  blender_adaptive_threshold=br['threshold'],blender_image=metrics))
    metric=lambda k:compare(timer(completed,'tuligo_'+k),timer(completed,'blender_'+k))
    return dict(width=cfg['width'],height=cfg['height'],crop=cfg['crop'],spp_cap=cfg['spp'],
                shot=cfg['shot'],engine=metric('engine'),two_png=metric('png'),qa=check,samples=completed)

cycles=cycles_times()
result=dict(platform=platform.platform(),gpu=subprocess.check_output(
       ['nvidia-smi','--query-gpu=name,driver_version','--format=csv,noheader']).decode().strip(),
       mode=mode,unit='seconds',ratio='median(Blender) / median(Tuligo)',
       basis='Per-asset one launch warmup excluded. Seven full geometry builds, three separate renders per camera.',
       geometry='Recipe to memory mesh. Same topology, normals and UVs. bpy includes writing mesh data and updating scene. No textures, disk export or launch.',
       arrays='Recipe to arrays, prior to Blender datablock construction. Native Tuligo arrays already serve as the mesh.',
       engine='Tuligo model load, scene setup, GPU trace/readback, measured denoising. Cycles frame start to Finished. Excludes raw and final PNG exports.',
       outputs='Both render and save unfiltered and filtered RGB 16-bit PNG on E. No old-frame reuse. Excludes launch, design and independent review.',
       quality='Existing FILM/Q4 Tuligo work revalidated. Blender comparison checked against same image diagnostics and native crops, no independent product release.',
       files={p.name:fingerprint(p) for p in Path(__file__).parent.glob('*.py')})
for key in ['planter','sofa']:
    folder=root/key
    cfg=read(folder/'config.json')
    settings=read(folder/mode/'settings.json')
    assert settings['source_sha256']==cfg['sha256'] and '4070' in settings['devices'][0]
    assert cfg['approved'] and cfg['level']=='FILM' and cfg['quality']=='Q4'
    result[key]=dict(tuligo=cfg['release'],cycles=settings,model=model(folder,cfg),
                     views={k:images(folder,k,v) for k,v in cfg['shots'].items()})
    def row(k,r):
        print(key,k,*(round(v,6) for v in [r['tuligo']['median'],r['blender']['median'],r['ratio']]))
    for k in ['native_mesh','arrays_only']:row(k,result[key]['model'][k])
    for k,s in result[key]['views'].items():
        row(k+'_engine',s['engine'])
        row(k+'_two_png',s['two_png'])
save(Path(sys.argv[2]),result)
