"""Regression on a prepared studio shot. Does not change the source study."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tuligo.engine.iterate import frame_art
from tuligo.engine.revisions import Frames
from tuligo.engine import aec_release


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def run(source, target, slot, width, spp, adaptive=False, short=False):
    source = source.resolve(strict=True)
    target = target.resolve()
    target.mkdir(parents=True, exist_ok=False)
    engine = Path(aec_release.__file__).parent
    exe = Path(os.environ.get('CARGO_TARGET_DIR',aec_release.default_target()))/'release'/'waterframe'
    if os.name == 'nt':
        exe=exe.with_suffix('.exe')
    for file in ('context.json','shot.json','floor.bin'):
        if (source/file).is_file():
            shutil.copyfile(source/file,target/file)
    bindings = source/'rounds/frame-bindings.json'
    if not bindings.is_file():
        bindings=source/'bindings.json'
    env = dict(os.environ, AEC_MODEL=str(source/'Plant.glb'), AEC_PBR=str(bindings),
               AEC_RUNTIME=str(engine/'runtime'),AEC_LIBRARY=str(engine.parent),PREVIEW='1',
               TULIGO_TRACK_MATERIALS='1')
    art=json.loads((source/'art.json').read_bytes())
    if not adaptive:
        art.pop('adaptive',None)
    elif art.get('adaptive',{}).get('min_spp',spp+1)>spp:
        art['adaptive']=dict(min_spp=max(16,spp//4),relative_error=.035)
    edit={'pbr':{slot:{'gain':.32,'roughness_mul':.84,'tint':[.82,.72,1.]}}}
    stages=[{},edit]
    if not short:
        stages.extend([{**edit,'look':{'exposure':.43}}, {}, {'look':{'fill':.12}},{}])
    manifest=[]
    try:
        worker=Frames(True)
        for i,change in enumerate(stages):
            name=f'v{i}'
            artfile=target/(name+'-art.json')
            artfile.write_text(json.dumps(frame_art(art,change)),'utf8')
            env['AEC_ART']=str(artfile)
            with (target/(name+'.log')).open('x',encoding='utf8') as log:
                worker.render([exe,str(width),str(spp),name],target,env,log,'scene')
            info=json.loads((target/(name+'.json')).read_bytes())
            print(name,round(info['to_png_s'],4),info['reuse'],flush=True)
            manifest.append(dict(frame=name,seconds=info['to_png_s'],**info['reuse']))
    finally:
        worker.close()
    for item in manifest:
        name=item['frame']
        env['AEC_ART']=str(target/(name+'-art.json'))
        with (target/(name+'-cold.log')).open('xb') as log:
            subprocess.run([exe,str(width),str(spp),name+'-cold'],env=env,cwd=target,
                           stdout=log,stderr=subprocess.STDOUT,check=True)
        item['cold_s']=json.loads((target/(name+'-cold.json')).read_bytes())['to_png_s']
        item['bytes_equal']=digest(target/(name+'.png'))==digest(target/(name+'-cold.png'))
        item['image_sha256']=digest(target/(name+'.png'))
        print(name,item['cold_s'],item['bytes_equal'],flush=True)
    (target/'result.json').write_text(json.dumps(manifest,indent=2),'utf8')
    assert all(row['bytes_equal'] for row in manifest)
    assert manifest[0]['image_sha256']!=manifest[1]['image_sha256']
    assert manifest[1]['pipeline_reused'] and manifest[1]['reused_pixels']>0
    if not short:
        assert manifest[2]['traced_pixels']==0
        assert manifest[4]['reused_pixels']==manifest[5]['reused_pixels']==0
        assert manifest[0]['image_sha256']==manifest[3]['image_sha256']==manifest[5]['image_sha256']


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('source',type=Path)
    p.add_argument('target',type=Path)
    p.add_argument('--slot',default='Lemon')
    p.add_argument('--width',type=int,default=448)
    p.add_argument('--spp',type=int,default=37)
    p.add_argument('--adaptive',action='store_true')
    p.add_argument('--short',action='store_true')
    run(**vars(p.parse_args()))
