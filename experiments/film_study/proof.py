"""Exercise full-size photography before a production revision. Leaves decisions pending."""
import sys
from tuligo.engine import atelier,authoring
from tuligo.engine.diagnose import frame_metrics,frame_issues
from tuligo.engine.fitting import assess
from tuligo.engine.plan import prepare
from study import root,api,cameras,save

def proof(subject,tag):
    home=root/subject
    work=home/tag
    recipe=atelier.collection(subject,{k:v['value'] for k,v in authoring.example(subject)['parameters'].items()})
    api.forge(recipe,work)
    scene=work/'model-0000.glb'
    _,views,contract,_=prepare(home/'plan.json')
    fit=assess(scene,views,contract)
    print(fit['failures'],[v['iou'] for v in fit['views'].values()])
    save(work/'fit.json',fit)
    art=atelier.lighting(subject,recipe['materials'])
    for view,w in [('macro',1920),('reverse',1536),('hero',2560)]:
        look=art if view!='reverse' else {k:art[k] for k in ('pbr','ray_scale')}
        r=api.trace(scene,work/view,shot=cameras(subject)[view],width=w,spp=512,art=look,adaptive=True)
        report=frame_metrics(r['image'])
        save(work/view/'metrics.json',report)
        print(view,report['residual_p95'],report['bright_fraction'],frame_issues(report,{}),flush=True)

if __name__=='__main__':
    proof(sys.argv[1],sys.argv[2])
