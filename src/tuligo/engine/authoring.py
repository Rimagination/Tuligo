"""Reusable native assembly recipes. All geometry in metres, Z up."""
from math import isfinite


def positive(value):
    return type(value) in (int,float) and isfinite(value) and value>0


def recipe(kind, params, brief):
    style=brief['selected']['style']
    detail=brief['selected']['level']
    if detail=='FILM' and kind in ('planter','sofa') and style in ('photo','realistic','cinema'):
        from .atelier import collection
        return collection(kind,params)
    resolution={'L1':8,'L2':16,'L3':32,'L4':48,'L5':48,'FILM':64}[detail]
    size=64 if resolution<24 else 256 if resolution<48 else 512
    parts, materials={}, {}

    def paint(name, color, rough, grain):
        if style in ('clay','technical'):
            color,rough,grain=[.82,.84,.87],.75,0
        elif style in ('cartoon','anime','lowpoly'):
            color=[min(1.,max(.08,(c-.45)*1.24+.45)) for c in color]
            rough,grain=.76,0
        elif style in ('stopmotion','painted','miniature'):
            rough,grain=.85,.16
        materials[name]=dict(color=color,roughness=rough,variation=grain,
                             cells=32,relief=grain*.05,size=[size,size],seed=31)
    def panel(key,mat,center,dimensions,soft=False):
        spec=dict(type='panel',center_m=list(center),size_m=list(dimensions),material=mat)
        if soft:
            spec.update(type='cushion',resolution=resolution,power=4.5 if style!='cartoon' else 3.2)
        parts[key]=spec
    def values(*keys):
        if set(params)!=set(keys) or not all(positive(v) for v in params.values()):
            raise ValueError('Expected positive dimensions in metres: '+', '.join(keys))
        return [params[k] for k in keys]

    if kind=='tank':
        x,y,h,t=values('length','width','depth','wall')
        paint('Concrete',[.67,.71,.70],.84,.08)
        panel('Base','Concrete',(0,0,t/2),(x+2*t,y+2*t,t))
        for sign,a,b in [(-1,'West','South'),(1,'East','North')]:
            panel(a,'Concrete',(sign*(x+t)/2,0,t+h/2),(t,y+2*t,h))
            panel(b,'Concrete',(0,sign*(y+t)/2,t+h/2),(x,t,h))
    elif kind=='planter':
        d,h,t,bore=values('diameter','height','wall','drain')
        r=d/2
        if t>=min(.17*r,.17*h) or bore>=r*.65:
            raise ValueError('The wall or drain would close the planter')
        paint('Stoneware',[.17,.52,.47],.29,.075)
        profile=[[r*.65,0],[r*.71,.08*t],[r*.74,t],[r*.81,h*.24],
                 [r*.94,h*.71],[r*.96,h-t],[r,h-.75*t],[r,h-.25*t],
                 [r-.25*t,h],[r-.95*t,h],[r-1.2*t,h-.25*t],
                 [r*.96-t,h-1.1*t],[r*.94-t,h*.71],[r*.81-t,h*.24],
                 [r*.74-t,t*1.4],[r*.65-t,t],[bore/2,t],[bore/2,0]]
        parts['Pot']=dict(type='vessel',center_m=[0,0,0],material='Stoneware',
                          profile_m=profile,resolution=resolution*4)
    elif kind=='sofa':
        w,d,h=values('width','depth','height')
        paint('Weave',[.81,.56,.32],.92,.14)
        paint('Wood',[.28,.14,.07],.37,.09)
        panel('Rail','Wood',(0,0,.17*h),(.91*w,.9*d,.14*h))
        for i in (-1,1):
            for j in (-1,1):
                panel(f'Foot_{i}_{j}','Wood',(i*w*.392,j*d*.365,h*.05),(.05*w,.10*d,.1*h))
            panel('Arm_'+str(i),'Weave',(i*w*.444,0,h*.455),(.112*w,d,.43*h),True)
            panel('Seat_'+str(i),'Weave',(i*w*.194,-.111*d,h*.37),(.388*w,.778*d,.26*h),True)
            panel('Back_'+str(i),'Weave',(i*w*.194,.389*d,h*.62),(.388*w,.222*d,.76*h),True)
    else:
        raise ValueError('Unknown native template')
    return dict(parts=parts,materials=materials)


def example(kind):
    film=kind in ('film-planter','film-sofa')
    if film:
        kind=kind[5:]
    if kind=='tank':
        dims=dict(length=10,width=5,depth=3,wall=.22)
        checks={'clear_length':dict(gap=['West','East'],axis='x',target='length'),
                'clear_width':dict(gap=['South','North'],axis='y',target='width'),
                'depth':dict(span=['South'],axis='z',target='depth'),
                'thickness':dict(span=['Base'],axis='z',target='wall'),
                'volume':dict(product=['clear_length','clear_width','depth'],expected=150,tolerance=.01)}
    elif kind=='planter':
        dims=dict(diameter=.24,height=.205,wall=.009,drain=.024)
        checks={'rim':dict(span=['Pot'],axis='x',target='diameter'),
                'height':dict(span=['Pot'],axis='z',target='height')}
    elif kind=='sofa':
        dims=dict(width=1.92,height=.865,depth=.91)
        checks={'width':dict(span=['Arm_-1','Arm_1'],axis='x',target='width'),
                'depth':dict(span=['Arm_-1'],axis='y',target='depth'),
                'height':dict(span=['Foot_1_1','Back_1'],axis='z',target='height')}
    else:
        raise ValueError('Choose tank, planter or sofa')
    if film and kind=='planter':
        checks={'diameter':dict(span=['Porcelain'],axis='x',target='diameter'),
                'height':dict(span=['Porcelain','Footring'],axis='z',target='height')}
    elif film:
        checks={'width':dict(span=['LeftArm','RightArm'],axis='x',target='width',tolerance=.009),
                'depth':dict(span=['Rear','LeftArm','RightArm'],axis='y',target='depth',tolerance=.009),
                'height':dict(span=['LeftFrontLeg','LeftBack','RightBack'],axis='z',
                              target='height',tolerance=.013)}
    for v in checks.values():
        v.setdefault('tolerance',.001)
        v['source']='brief'
    return dict(intent='intent.json',template=kind,datum='local Z up, origin at base centre',
                parameters={k:dict(value=v,unit='m',source='brief') for k,v in dims.items()},
                sources={'brief':dict(origin='design',note='Replace example values with approved design inputs')},
                checks=checks)
