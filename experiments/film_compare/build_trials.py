"""Fresh recipes, no prior GLBs or texture caches. Timers exclude file comparison."""
from pathlib import Path
import json, os, subprocess, sys, time
from open_study import read, save, same

root=Path(os.environ['FBC'])
exe=Path(os.environ['WATERFRAME'])
count=int(sys.argv[1])
for i in range(count):
    for k in (('planter','sofa') if not i%2 else ('sofa','planter')):
        cfg=read(root/k/'config.json')
        src=Path(cfg['source'])
        for mode in (['gpu','cpu'] if i%2 else ['cpu','gpu']):
            # Only 3 CPU controls plus a warmup are needed for the fallback.
            if mode=='cpu' and i>3:continue
            dest=root/k/('full-'+mode)/f'r{i}'
            dest.mkdir(parents=True)
            cmd=[exe,'--forge-gpu' if mode=='gpu' else '--forge',src/'recipe.json',dest]
            with (dest/'build.log').open('wb') as log:
                t=time.perf_counter()
                subprocess.run(cmd,cwd=dest,stdout=log,stderr=subprocess.STDOUT,check=True)
                wall=time.perf_counter()-t
            native=read(dest/'native.json')
            row=native['frames'][0]
            equal=same(dest/row['model'],src/'model.glb')
            assert equal, dest
            if mode=='gpu':
                assert sorted(row['gpu_parts'])==sorted(read(src/'recipe.json')['parts'].keys())
                assert row['gpu_vertices']>0
            save(dest/'time.json',dict(row,recipe_s=native['recipe_s'],whole_s=native['total_s'],process_s=wall,identical=equal))
            print(k,i,mode,round(row['geometry_s']*1000,3),round(native['total_s'],3),flush=True)
