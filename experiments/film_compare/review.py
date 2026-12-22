"""Inspect native resolution crops and keep diagnostic numbers separate from human review."""
from pathlib import Path
from tuligo.engine.camera import read,save
from tuligo.engine.diagnose import frame_metrics,frame_issues
from tuligo.engine.quality import fingerprint
import numpy as np
from PIL import Image
import os,sys

root=Path(os.environ['FBC'])
def stats(path,raw,rect):
    metrics=frame_metrics(path)
    with Image.open(path) as f,Image.open(raw) as r:
        assert f.size==r.size
        rgb=np.array(f.crop(rect).convert('RGB'),float)
        before=np.array(r.crop(rect).convert('RGB'),float)
        crop=rgb.mean(2)
        delta=abs(rgb-before)
        metrics.update(raw_sha256=fingerprint(raw),issues=frame_issues(metrics,{}),
           rgb_mean=rgb.mean((0,1)).tolist(),detail_rms=float(crop.std()),
           gray_gradient=float((np.abs(np.diff(crop,axis=0)).mean()+np.abs(np.diff(crop,axis=1)).mean())/2),
           denoise_mean=float(delta.mean()),denoise_p95=float(np.percentile(delta,95)))
        return metrics
def audit(key,mode):
    base=root/key
    cfg=read(base/'config.json')
    work=base/mode
    result={}
    for shot,spec in cfg['shots'].items():
        native=base/('T-'+shot+'0')/'frames'
        a,b=native/'0000.png',work/(shot+'0.png')
        ar,br=native/'0000-unfiltered.png',work/(shot+'0-raw-0001.png')
        rect=spec['crop']
        if not (work/(shot+'0.json')).exists():continue
        result[shot]={k:stats(view,raw,rect) for k,view,raw in [('Tuligo',a,ar),('Blender',b,br)]}
        for k,d in result[shot].items():
            assert (d['width'],d['height'])==(spec['width'],spec['height'])
            print(key,shot,k,d['residual_p95'],round(d['gray_gradient'],3),
                  round(d['denoise_mean'],3),d['issues'])
        # QA sheet only. Top to bottom are before and after. No sharpening or rescaling of crops.
        x,y,r,t=rect
        w,h=r-x,t-y
        crop=Image.new('RGB',(2*w,2*h))
        for i,file in enumerate([ar,br,a,b]):
            with Image.open(file) as f:crop.paste(f.crop(rect),((i%2)*w,(i//2)*h))
        crop.save(work/(shot+'-crops.png'))
        pair=Image.new('RGB',(1120,int(560*spec['height']/spec['width'])))
        for i,file in enumerate([a,b]):
            with Image.open(file) as f:pair.paste(f.resize((560,pair.height),Image.Resampling.LANCZOS),(i*560,0))
        pair.save(work/(shot+'-pair.png'))
    if len(result)==2:save(work/'review.json',result)

for key in sys.argv[2:]:audit(key,sys.argv[1])
