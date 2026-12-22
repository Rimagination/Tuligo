"""Inspect full renders and compose unchanged-pixel comparison crops for the reviewer."""
from pathlib import Path
from PIL import Image
import cv2, numpy as np, os, sys
from tuligo.engine.diagnose import frame_metrics,frame_issues
from open_study import read, save, same

root=Path(os.environ['FBC'])
cv2.setNumThreads(1)
modes=['original','shared'+os.getenv('SUFFIX',''),'fresh']
for k in ('planter','sofa'):
    folder=root/k
    cfg=read(folder/'config.json')
    data={}
    for name,spec in cfg['shots'].items():
        x,y,x1,y1=spec['crop']
        w,h=x1-x,y1-y
        rect=(x,y,x1,y1)
        audit=Image.new('RGB',(w*3,h*2))
        overview=Image.new('RGB',(1440,round(480*spec['height']/spec['width'])))
        data[name]={}
        for j,mode in enumerate(modes):
            group=folder/mode
            f=group/(name+'0.png')
            measurements=[]
            for trial in range(3):
                file=group/f'{name}{trial}.png'
                metrics=frame_metrics(file)
                assert (metrics['width'],metrics['height'])==(spec['width'],spec['height'])
                measurements.append(dict(metrics,issues=frame_issues(metrics,{})))
            if mode=='fresh':
                raw=folder/'evidence'/(name+'0-raw-0001.png')
                diag=folder/'evidence'/(name+'0.png')
            else:
                raw=group/(name+'audit-unfiltered.png')
                diag=group/(name+'audit.png')
                assert same(f,diag)
            with Image.open(f) as im:
                overview.paste(im.resize((480,overview.height),Image.Resampling.LANCZOS),(j*480,0))
                crop=im.crop(rect).convert('RGB')
                audit.paste(crop,(j*w,h))
            with Image.open(raw) as im:
                before=im.crop(rect).convert('RGB')
                audit.paste(before,(j*w,0))
            a=np.asarray(crop,float)
            g=a.mean(2)
            val=np.abs(np.asarray(before,float)-a)
            diff=cv2.absdiff(cv2.imread(str(f),-1),cv2.imread(str(diag),-1))
            result=dict(metrics=measurements,detail_std=float(g.std()),
                gradient=float((abs(np.diff(g,axis=0)).mean()+abs(np.diff(g,axis=1)).mean())*.5),
                removed_mean=float(val.mean()),removed_p95=float(np.percentile(val,95)),
                audit_rgb_max_16bit=int(diff.max()),audit_rgb_mae_255=float(diff.mean()/257))
            if name=='macro' and mode!='fresh':
                ref=Path(os.environ['HIGH'])/(k+'-macro')/'high-unfiltered.png'
                hi=cv2.imread(str(ref),-1).astype(np.float32)
                assert hi.shape[:2]==(spec['height'],spec['width'])
                err=(cv2.imread(str(f),-1)-hi)/257.
                result['rmse_2048_raw']=float(np.sqrt(np.mean(err**2)))
            data[name][mode]=result
            print(k,name,mode,round(result['gradient'],3),[m['issues'] for m in measurements],
                  round(result.get('rmse_2048_raw',0.),3),round(result['audit_rgb_mae_255'],4),flush=True)
        audit.save(folder/(name+'-detail'+os.getenv('SUFFIX','')+'.png'))
        overview.save(folder/(name+'-views'+os.getenv('SUFFIX','')+'.png'))
    save(folder/('quality7'+os.getenv('SUFFIX','')+'.json'),data)
