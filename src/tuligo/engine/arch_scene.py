"""Optional site layer. Framing and camera-space tree clearance derive from this model."""
import random
from math import sin,cos,pi
import numpy as np
from tuligo.engine.arch_mesh import group,box,cap,pave,recess
from tuligo.engine.arch_intake import write
from tuligo.engine.arch_review import project

def paving(q):
    group('Site','Paving','Estimated landscape / excluded from the building','assumed')
    margin=q['plinth_step']*(q['steps']-1)
    w,l=q['width']+2*margin,q['length']+2*margin
    depth=max(3.76,q['width']*.19)
    outer=w+depth*2
    box(pave,0,0,-.152,outer,l+2*depth,.31)
    for k in (-1,1):
        box(cap,0,k*(l/2+depth),-.036,outer,.211,.151)
        box(cap,k*(w/2+depth),0,-.036,.21,l+2*depth,.151)
    for x in np.arange(-outer/2,outer/2,1.406):
        box(recess,x,0,.003,.012,l+depth*2,.002)
    for y in np.arange(-l/2-depth,l/2+depth,1.406):
        box(recess,0,y,.003,outer,.013,.002)
    start=-l/2-depth
    pathw=q['approach_width'] if q['approach'] else min(w*.37,10)
    pathw=min(pathw,w)
    box(pave,0,start-64,-.141,pathw,128,.31)
    for x in np.arange(-pathw/2,pathw/2,.982):
        box(recess,x,start-36,.014,.013,72,.002)
    for y in np.arange(start-72,start,1.163):box(recess,0,y,.014,pathw,.014,.002)
    for s in (-1,1):box(cap,s*pathw/2,start-64,-.042,.174,128,.158)

def environment(folder,shot,corners,settings,*,profile=None,q=None,view_index=0):
    v=np.array([[-620,-620,-.016],[620,-620,-.016],[620,620,-.016],[-620,620,-.016]],'<f4')
    (folder/'ground.bin').write_bytes(v.tobytes()+np.array([0,1,2,0,2,3],'<u4').tobytes())
    rng=random.Random(339)
    rr=rng.uniform
    s=shot['eye_m']
    a=np.arctan2(s[0]-shot['target_m'][0],shot['target_m'][1]-s[1])
    w,l,h=np.ptp(corners,axis=0)
    across=w*cos(a)+l*sin(a)
    span=max(l,w)*.685+4
    trees=[];shrubs={'0':[],'2':[]}
    for i in range(77):
        u,v=rr(-span*2,span*2),rr(span,span*2.32)
        size=rr(.45,.99)*h
        trees.append([u*cos(a)-v*sin(a),u*sin(a)+v*cos(a),-.064,i%2,size,size,size,rr(0,360)])
    # The bounds are conservative for the foreground. Move only the scenery.
    bounds=project(corners,shot)[:,0]
    corrections=0
    for sign in [-1,1]:
        for i in range(17):
            x=across*.56+5+rr(.07,.68)*span
            y=rr(-.83,.773)*span
            height=rr(.533,1.22)*h
            for attempt in range(40):
                X,Y=sign*x*cos(a)-y*sin(a),sign*x*sin(a)+y*cos(a)
                uv=project(np.array([[X,Y,0],[X,Y,height]]),shot)
                margin=height*.47*shot['lens_mm']/36/max(1,np.linalg.norm(np.array(s[:2])-[X,Y]))
                if (sign<0 and uv[:,0].max()+margin<bounds.min()+.044 or
                    sign>0 and uv[:,0].min()-margin>bounds.max()-.044):break
                corrections+=1
                x+=.045*span
            else:continue
            trees.append([X,Y,-.085,i%2,height*.873,height*.9,height,rr(0,360)])
            for j in range(5):
                shrubs[str(2*(j%2))].append([X+rr(-3,3),Y+rr(-2,2),-.072,rr(2,5),rr(2,5),rr(1,3.15)])
    context=dict(meshes=[dict(n=4,file='ground.bin',kind='land',mat={'rgb':[.186,.349,.084],'m':0,'r':1})],
        trees=trees,shrubs=shrubs)
    def tex(name,tile,tint):
        return dict(asset='mat.mc.'+name+'@1',tile_m=tile,tint=tint,gain=1,normal_scale=.61,roughness_mul=.91)
    art=dict(exposure=.939,fill=1.215,direct=6.35,warmth=.514,sun_angle=1.48,sky=.491,air=-2.55,shoulder=.695,
             glare=.22,scatter=.17,contrast=1.055,saturation=1.053,grain=.235,leaf=.476,grove=.42,leaf_spray=1)
    art['pbr']=dict(Marble=tex('precast',2.9,[.921,.872,.775]),Limestone=tex('precast',2.4,[.862,.802,.686]),
        Granite=tex('walk',2.44,[.91,.89,.838]),Ashlar=tex('precast',3.2,[.813,.757,.645]))
    art.update(settings.get('art',{}))
    if profile=='park':
        from tuligo.engine import appearance,park
        state=dict.fromkeys(appearance.CATEGORIES,4)
        original=appearance.camera(shot)
        shot=appearance.light_setup(shot,state,view_index)
        art=appearance.settings(art,state,q)
        context=appearance.site(context,q,state)
        park.apply(art,context,shot,q,state)
        if original!=appearance.camera(shot):raise ValueError('Changed camera')
    write(folder/'context.json',context)
    write(folder/'art.json',art)
    write(folder/'shot.json',shot)
    write(folder/'review.json',dict(regions={'structure':[.28,.29,.72,.68],'base':[.25,.71,.75,.86]},
         spots=[[.5,.312],[.346,.448],[.508,.615],[.648,.728]]))
    return corrections

