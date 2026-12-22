"""Time model-open to one finished PNG. Separate slower audit reruns write raw images."""
import os, sys, shutil
from pathlib import Path
from types import SimpleNamespace
from open_study import read, save, render, same

root=Path(os.environ['FBC'])
prepared=Path(os.environ['PREPARED'])
args=SimpleNamespace(exe=Path(os.environ['WATERFRAME']))
dll=Path(os.environ['OIDN_LIB'])
modes={'original':[], 'shared':['--oidn-shared',dll,'--sobol'], 'sobol':['--sobol']}
for rep in map(int,sys.argv[1:]):
    for key in os.getenv("ITEMS","planter sofa" if rep%2==0 else "sofa planter").split():
        cfg=read(root/key/'config.json')
        for shot,spec in cfg['shots'].items():
            src=prepared/key/('T-'+shot+'0')
            scene=root/key/('scene-'+shot)
            rebuilt=root/key/'full-gpu/r1/model-0000.glb'
            assert same(rebuilt,src/'Plant.glb') and same(rebuilt,Path(cfg['source'])/'model.glb')
            if not scene.exists():
                scene.mkdir()
                for file in ('art.json','shot.json','context.json','floor.bin','bindings.json'):
                    shutil.copyfile(src/file,scene/file)
                shutil.copyfile(rebuilt,scene/'Plant.glb')
            assert same(rebuilt,scene/'Plant.glb')
            art=read(scene/'art.json')
            order=os.getenv('VARIANTS','original shared').split()
            for mode in (order if rep%2==0 else reversed(order)):
                out=root/key/(mode+os.getenv('SUFFIX',''))
                out.mkdir(exist_ok=True)
                name=out/(shot+('audit' if rep<0 else str(rep)))
                policy=dict(art,review_raw=rep<0)
                if mode!='original':
                    policy.setdefault('adaptive',dict(min_spp=128,relative_error=.035))
                config=name.with_name(name.name+'-art.json')
                save(config,policy)
                row,=render(args,scene,config,modes[mode],spec['width'],spec['spp'],[name])
                assert row['height']==spec['height']
                output=name.with_suffix('.png')
                exact=same(output,Path(spec['reference']))
                if mode=='original':assert exact,output
                if rep<0:
                    assert same(output,out/(shot+'0.png')),output
                print(key,shot,mode,rep,round(row['to_png_s'],4),
                      round(row.get('sampling',{}).get('mean_spp',row['spp']),1),exact,flush=True)
