"""Direct Tuligo still benchmark. No export of an extra GLB in this path."""
import os,subprocess,sys,time
from pathlib import Path
from native import assets, out, read, save, fingerprint, executable
from tuligo.engine import proof

exe,env=executable()
for i in range(3):
    for item in (list(assets) if i%2==0 else list(reversed(assets))):
        for name,spec in read(out/item/'config.json')['shots'].items():
            project=out/item/('T-'+name+'0')
            dest=out/item/sys.argv[1]
            dest.mkdir(exist_ok=True)
            path=dest/(name+str(i))
            opts=proof.options([str(project),'--width',str(spec['width']),'--spp',str(spec['spp']),'--rounds','1'])
            params=proof.environment(opts)
            params.update(AEC_PBR=str(project/'bindings.json'),AEC_ART=str(project/'art.json'))
            cmd=[exe,str(spec['width']),str(spec['spp']),path]
            with path.with_suffix('.log').open('xb') as log:
                start=time.perf_counter()
                subprocess.run(cmd,cwd=project,stdout=log,stderr=subprocess.STDOUT,env=params,check=True)
                elapsed=time.perf_counter()-start
            timing=read(path.with_suffix('.json'))
            same=fingerprint(path.with_suffix('.png'))==fingerprint(Path(spec['reference']))
            raw_same=fingerprint(Path(str(path)+'-unfiltered.png'))==fingerprint(project/'frames/0000-unfiltered.png')
            print(item,name,i,round(timing['to_png_s'],4),round(elapsed,4),same,raw_same,flush=True)
            save(path.with_suffix('.check.json'),dict(wall_s=elapsed,source_identical=same,raw_identical=raw_same))
            if not same or not raw_same:raise RuntimeError('Frame or raw pass changed')
