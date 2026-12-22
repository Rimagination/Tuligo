import os,sys
from pathlib import Path
from tuligo import api
from tuligo.engine import atelier
from tuligo.engine.camera import save,read
from tuligo.engine.authoring import example
root=Path(os.environ['TULIGO_LAB'])

def shot(eye,aim,lens,ratio):
    return dict(eye_m=eye,target_m=aim,lens_mm=lens,height_ratio=ratio,sensor_mm=36.)

def cameras(subject):
    if subject=='planter':
        return {'hero':shot([.376,-.626,.35],[0,0,.10],77,.875),
                'macro':shot([.162,-.327,.25],[.004,-.107,.183],95,2/3),
                'reverse':shot([-.46,.65,.185],[0,0,.10],88,.875)}
    return {'hero':shot([2.04,-3.95,1.83],[0,0,.425],68,.6875),
            'macro':shot([.35,-1.10,.797],[.57,-.294,.419],77,2/3),
            'reverse':shot([-1.95,4.,1.72],[0,0,.425],68,.6875)}

def sketch(subject,tag):
    d=root/subject/tag
    doc=example(subject)
    recipe=atelier.collection(subject,{k:v['value'] for k,v in doc['parameters'].items()})
    api.forge(recipe,d)
    scene=d/'model-0000.glb'
    print('model',subject,scene.stat().st_size,flush=True)
    art=atelier.lighting(subject,recipe['materials'])
    save(d/'light.json',art)
    for view in ['hero','macro']:
        job=api.trace(scene,d/view,shot=cameras(subject)[view],width=864,spp=72,art=art)
        print(job['image'],job['warnings'],flush=True)
    qa=api.validate(scene,report=d/'qa.json')
    print('QA',qa['passed'],qa['geometry'].get('stats'),flush=True)
    scan=api.scan(scene,report=d/'assembly.json',budget=20000000)
    print('scan',scan.get('counts'),flush=True)

if __name__=='__main__':
    for subject in sys.argv[2:] or ['planter','sofa']:
        sketch(subject,sys.argv[1])
