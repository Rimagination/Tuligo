"""Run from the project checkout. Only read the two approved originals."""
import json,os,sys,time,hashlib,shutil,subprocess
from pathlib import Path
from tuligo import api,__version__
from tuligo.engine.camera import read, save
from tuligo.engine.quality import fingerprint
from tuligo.engine.iterate import iterate
from tuligo.engine.diagnose import frame_metrics,frame_issues
from tuligo.engine.forge import executable

out=Path(os.environ['FBC'])
assets={s:Path(os.environ['OFILM'])/s/r for s,r in [('planter','r2'),('sofa','r5')]}

def setup():
    for key,p in assets.items():
        dst=out/key
        dst.mkdir()
        ok=api.deliver(p/'revision',p/'assessment/observations.json',intent=p.parent/'intent.json',
            model=p/'model.glb',production=p,review=p/'assessment/production.json',check=True)
        if not ok.get('delivery_allowed'): raise RuntimeError(ok.get('blockers'))
        spec=read(p/'plan.json')['still']
        orig=read(p/'production.json')['record']
        art=read(p/'art.json')
        assert orig['intent']['selected']['level']=='FILM' and orig['intent']['production']['quality']=='Q4'
        macro=p/'revision/photos/macro'
        shots={'hero':dict(width=spec['width'],height=spec['height'],spp=spec['spp'],shot=spec['shot'],
                           crop=spec['crop'],reference=str(p/'still/000000.png'))}
        cfg=read(macro/'rounds/frame1.json')
        shots['macro']=dict(width=cfg['width'],height=cfg['height'],spp=cfg['spp'],shot=read(macro/'shot.json'),
                            crop=[640,384,1280,896],reference=str(macro/'rounds/frame1.png'))
        save(dst/'config.json',dict(item=key,release=__version__,source=str(p),sha256=fingerprint(p/'model.glb'),
             recipe_sha256=fingerprint(p/'recipe.json'),approved=True,level='FILM',quality='Q4',shots=shots,art=art))
        print('verified',key)
def geometry():
    exe,env=executable()
    for rep in range(8):
        for key in (list(assets) if rep%2==0 else list(reversed(assets))):
            p=assets[key]
            dst=out/key/('build'+str(rep))
            dst.mkdir()
            with (dst/'log.txt').open('wb') as log:
                start=time.perf_counter()
                subprocess.run([exe,'--forge',p/'recipe.json',dst],env=env,cwd=dst,stdout=log,stderr=subprocess.STDOUT,check=True)
                wall=time.perf_counter()-start
            frame=read(dst/'native.json')['frames'][0]
            digest=fingerprint(dst/frame['model'])
            if digest!=read(out/key/'config.json')['sha256']:raise RuntimeError('GLB drift')
            save(dst/'bench.json',dict(frame,sha256=digest,process_s=wall))
            print('geometry',rep,key,round(frame['geometry_s'],5),round(frame['total_s'],4))
def render(reps):
    for i in reps:
        for key in (list(assets) if i%2==0 else list(reversed(assets))):
            p=assets[key]
            root=out/key
            cfg=read(root/'config.json')
            for name,spec in cfg['shots'].items():
                # Match original sampling, primary and macro. Keep raw frame from same paths.
                art=dict(cfg['art'],review_raw=True)
                if name=='macro': art['adaptive']=read(p/'revision/photos/macro/art.json')['adaptive']
                dst=root/('T-'+name+str(i))
                start=time.perf_counter()
                info=iterate(p/'model.glb',{'frames':[{'nodes':{}}]},dst,width=spec['width'],spp=spec['spp'],
                             art=art,shot=spec['shot'],ratio=spec['height']/spec['width'],full_recompute=True)
                wall=time.perf_counter()-start
                frame=read(info['report'])['frames'][0]
                timing=frame['timing']
                image=dst/'frames/0000.png'
                metrics=frame_metrics(image)
                result=dict(png_s=timing['to_png_s'],process_s=wall,timing=timing,
                        matches_source=fingerprint(image)==fingerprint(Path(spec['reference'])),
                        metrics=metrics,issues=frame_issues(metrics,{}),raw=fingerprint(dst/'frames/0000-unfiltered.png'))
                save(dst/'bench.json',result)
                print('render',key,name,i,result['png_s'],result['matches_source'],result['issues'])
if __name__=='__main__':
    for arg in sys.argv[1:]:
        if arg=='setup':setup()
        elif arg=='geom':geometry()
        else:render([int(arg)])
