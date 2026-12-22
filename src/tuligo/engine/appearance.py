"""Deterministic visual variants. Never edit the geometry, layout, cameras or the initial project."""
from pathlib import Path
import shutil,time,copy,random
from tuligo.engine.arch_intake import read,write,sha
from tuligo.engine.blind_review import now
VIEWS=('Front','Corner')
LIGHTS={'azimuth_deg','elevation_deg','sun_from_right'}
CATEGORIES=('material','plant','paving','light')
def locked(base):
    paths=['Building.glb','Plant.glb','layout.json','model.sculta','contract.lock.json','checks.json']
    for key in VIEWS:
        paths.extend(key+'/'+name for name in ['Plant.glb','shot.json','art.json','review.json','ground.bin','context.json'])
        paths.append(key+'.jpg')
    hashes={p:sha(base/p) for p in paths}
    checks=read(base/'contract.lock.json')
    if checks['contract_sha256']!=hashes['checks.json']:
        raise ValueError("Modified measurement rules")
    for name,expected in checks['inputs'].items():
        source=(base/'sources'/name).resolve()
        if not source.is_relative_to((base/'sources').resolve()) or sha(source)!=expected:
            raise ValueError("Modified source data")
    return hashes

def camera(shot):return {k:v for k,v in shot.items() if k not in LIGHTS}
def settings(art,state,q):
    m,p,g,l=(state[k] for k in CATEGORIES)
    if set(state)!=set(CATEGORIES) or any(type(x) is not int or not 0<=x<=4 for x in state.values()):
        raise ValueError("Invalid visual levels")
    m,g,l=min(m,3),min(g,3),min(l,3)
    art.update(exposure=[.862,.837,.792,.775][l],fill=[1.12,1.05,1.13,1.089][l],
        direct=[5.87,6.15,4.76,7.18][l],warmth=[.33,.43,.23,.55][l],
        sun_angle=[1.36,1.54,2.53,1.34][l],cloud_cover=[.62,.337,.63,.171][l],
        sky_radiance=[.74,.826,.771,.903][l],contrast=[1.054,1.054,1.068,1.07][l],
        shoulder=.78,bloom=.096,glare=.093,optics=.99,saturation=1.04,leaf=.53,
        grove=.528,leaf_spray=1,grain=.11,grass=.78)
    art['materials'].update(turf=dict(color=[.178,.315,.086]),StoneShade=dict(color=[.30,.292,.264]),
        WornBronze=dict(color=[.149,.098,.044]),Bronze=dict(color=[.045,.042,.032]))
    art['surface_overrides']={'Site':{'Granite':'Plaza'}}
    pbr=art['pbr']
    for key,f,tile,tint in [('Marble','limewash',4.28,[.984,.975,.956]),('Limestone','limewash',3.88,[.903,.886,.857]),
            ('Ashlar','limewash',5.15,[.94,.91,.856]),('Granite','base_stone',3.6,[.943,.913,.826]),
            ('Plaza','flagstone',10.035,[.726,.719,.691])]:
        pbr[key]=dict(asset='mat.mc.precast@1' if key!='Plaza' else 'mat.mc.walk@1',tile_m=tile,
            finish=f,normal_scale=.64 if key!='Plaza' else .75,roughness_mul=.91,tint=tint,
            weather=([.62,.88,1.18,1.48][g] if key=='Plaza' else [.72,1.04,1.39,1.78][m]))
    if state['material']==4:
        for key in ('Marble','Ashlar','Limestone'):
            pbr[key].update(finish='drum_stone',grade_m=q['deck'],tile_m=q['height']*1.04,
                weather=1.86 if key=='Marble' else 1.43,normal_scale=.76)
        pbr['Granite'].update(weather=2.05,normal_scale=.83)
    if state['paving']==4:
        pbr['Plaza'].update(finish='old_paving',tile_m=8.47,normal_scale=.44,weather=1.69,tint=[.77,.747,.696])
    if state['light']==4:
        art.update(exposure=.814,fill=.89,direct=6.53,sky_radiance=.673,cloud_cover=.102,contrast=1.032,
            warmth=.382,sun_angle=.89,saturation=.985,shoulder=.916,bloom=.116,glare=.067)
    return art

def site(ctx,q,state):
    w=q['width']+2*q['plinth_step']*(q['steps']-1)
    length=q['length']+2*q['plinth_step']*(q['steps']-1)
    apron=max(3.76,q['width']*.19)
    x=w/2+apron;y=length/2+apron
    p=min(state['plant'],3)
    path=(q['approach_width'] if q['approach'] else min(w*.37,10))/2
    if x<path+1.25:raise ValueError('Insufficient garden strip')
    beds=[]
    for sign in [-1,1]:
        xx=sign*(x+path)*.5
        beds.extend([[xx,-y-5.86,x-path-.92,10.79,0],[sign*(x+2.39),-3,3.68,min(2*y,45),0],
            [sign*(path+.953),-y-1.321,1.035,1.82,.671+.071*p],
            [sign*(path+3.41),-y-1.72,3.81,2.18,.923+.089*p],
            [sign*(path+3.51),-y-2.932,4.95,1.06,.416+.039*p],
            [sign*(x+1.41),-y+.82,1.49,3.84,1.037+.065*p],
            [sign*(x+1.83),-3,2.4,9,1.16],
            [sign*(x-.91),-7.6,0.79,min(y-.9,22),-.003],
            [sign*(path-.35),-y-4.85,.68,9.51,-.014]])
    beds.extend([[0,-y+1.39,2*x-1,2.24,-.003],[0,-y-3.11,2*path,5.2,-.014]])
    ctx['planting']=dict(beds=beds,density=[.56,1.04,1.29,1.58][p])
    ctx['shrubs']={k:[r for r in a if r[1]>y+5] for k,a in ctx['shrubs'].items()}
    ctx['trees']=[t for t in ctx['trees'] if abs(t[0])>x+1.25 or t[1]>y+3.35]
    for a,b,height,k,rot in [(-x-3.51,-y-6.48,14.56,0,234),(x+14.93,-y-7.25,14.91,1,37),(-x-7.25,1.25,12.56,0,133),(x+12.03,9.78,13.25,0,41),
        (x+9.83,-1.19,13.47,0,73),(-x-4,3.1,14.1,0,291),(-x-2.56,-y-13.75,17.94,0,204)]:
        ctx['trees'].append([a,b,-.08,k,height*.868,height*.793,height,rot])
    if state['plant']==4:
        rng=random.Random(37070)
        # Uneven groups within the same grass strips. Keep the approach and building clear.
        meadow=[b for b in beds if b[4]==0]
        meadow += [[-path-.82,-y-1.42,.84,1.97,.66],[-path-2.04,-y-1.31,1.39,1.48,.97],
            [-path-4.01,-y-1.67,1.7,2.27,1.32],[-path-3.7,-y-2.94,2.49,.95,.58],
            [-x+1.41,-y-1.81,2.09,1.87,.68],[path+3.35,-y-1.52,1.76,1.91,.93],
            [path+2.61,-y-2.03,1.01,1.04,.53],[path+1.57,-y-3.48,1.45,1.39,.53],
            [path+4.37,-y-1.91,1.27,1.21,1.18],[x-1.34,-y-1.17,1.96,1.23,.64]]
        for sign in [-1,1]:
            for a,b,w,h,r in [(1.31,-y+1.72,1.37,3.04,.79),(1.95,-y+3.13,.88,1.23,1.23),
                    (1.39,-3.9,1.76,5.94,1.34),(1.09,-2.21,1.07,1.95,.54)]:
                meadow.append([sign*(x+a),b,w,h,r*rng.uniform(.79,1.06)])
            meadow += [[sign*(x-.62),-6,.93,y,-.003],[sign*(path-.57),-y-4.86,.77,8.82,-.014]]
        meadow += [[-x*.29,-y+.87,4.33,1.36,-.003],[x*.41,-y+.69,4.71,.92,-.003],
            [-path*.71,-y-2.41,.82,2.31,-.014]]
        ctx['planting']=dict(beds=meadow,density=1.33)
        for t in ctx['trees']:
            if abs(t[0])>x and t[1]>-y:
                t[4]*=rng.uniform(.735,1.26)
                t[5]*=rng.uniform(.71,1.18)
                t[6]*=rng.uniform(.76,1.27)
        for i in range(62):
            if i<36:
                a,b=rng.uniform(-36,36),y+rng.uniform(5.7,12.7)
            else:
                a,b=(-1 if i%2 else 1)*(x+rng.uniform(7.7,14.7)),rng.uniform(-11,20)
            height=rng.uniform(.89,2.34)
            ctx['shrubs'].setdefault(str(i%3),[]).append([a,b,-.12,rng.uniform(2.4,5.4),rng.uniform(2.5,4.0),height])
        ctx['trees'].append([-x-3.28,-y-4.09,-.083,1,10.27,9.36,10.98,97])
    return ctx

def light_setup(orig,state,index):
    shot=copy.deepcopy(orig)
    l=state['light']
    shot.update(azimuth_deg=[-132,-146,-112,-148,-140][l],
                elevation_deg=[34,27.2,41,21,26.67][l],sun_from_right=False)
    if index:shot.update(azimuth_deg=[-39,-123,-37,-138,-140][l])
    return shot

def check_variant(base,path,state,lock,record):
    if record['state']!=state or record['locked']!=lock or record['preview']:
        raise ValueError('Wrong round')
    if set(record['images'])!=set(VIEWS):raise ValueError('Missing view')
    q=read(base/'layout.json')['schedule']
    for i,k in enumerate(VIEWS):
        folder=path/k
        item=record['images'][k]
        if item['preview_sha256']!=sha(path/(k+'.jpg')) or item['png']!=sha(path/(k+'.png')):
            raise ValueError('Changed image')
        for file in ('Plant.glb','ground.bin','review.json','checks.json','contract.lock.json'):
            entry=k+'/'+file if file in ['ground.bin','review.json'] else file
            if sha(folder/file)!=lock[entry]:raise ValueError('Changed geometry or inputs')
        expected={'shot':light_setup(read(base/k/'shot.json'),state,i),
            'art':settings(read(base/k/'art.json'),state,q),
            'context':site(read(base/k/'context.json'),q,state)}
        if record.get('profile')=='park':
            from tuligo.engine import park
            park.apply(expected['art'],expected['context'],expected['shot'],q,state)
        elif record.get('profile') is not None:raise ValueError('Unknown profile')
        for key,value in expected.items():
            if read(folder/(key+'.json'))!=value:raise ValueError('Changed '+key)
        t=item['trace']
        if (t['width'],t['height'],t['spp'])!=[(3840,2400,256),(2880,1800,160)][i] or t['retone']:
            raise ValueError('Changed render settings')
        audit=read(folder/'rounds'/'Look-audit.json')
        if audit['scene_sha256']!=lock['Plant.glb'] or audit['summary']['counts']['match']!=len(audit['rules']):
            raise ValueError('Failed geometry audit')
        if item['quality']!=read(folder/'rounds'/'Look1-quality.json'):
            raise ValueError('Inconsistent quality metrics')

def make(base,out,state,small=False,profile=None):
    before=locked(base); t0=time.perf_counter()
    record=dict(start=now(),preview=small,locked=before,state=state,images={})
    if profile not in (None,'park'):raise ValueError("Unknown visual profile")
    if profile:record['profile']=profile
    out.mkdir(exist_ok=False)
    write(out/'plan.json',record)
    q=read(base/'layout.json')['schedule']
    from tuligo.engine import proof
    runtime=proof.Runtime(offline=True)
    for i,key in enumerate(VIEWS):
        folder=out/key;folder.mkdir()
        for item in ['Plant.glb','checks.json','contract.lock.json']:
            shutil.copyfile(base/item,folder/item)
        shutil.copyfile(base/key/'ground.bin',folder/'ground.bin')
        shutil.copyfile(base/key/'review.json',folder/'review.json')
        if sha(folder/'Plant.glb')!=before[key+'/Plant.glb']:raise ValueError('Source model mismatch')
        orig=read(base/key/'shot.json')
        shot=light_setup(orig,state,i)
        art=settings(read(base/key/'art.json'),state,q)
        context=site(read(base/key/'context.json'),q,state)
        if profile=='park':
            from tuligo.engine import park
            park.apply(art,context,shot,q,state)
        write(folder/'shot.json',shot)
        write(folder/'art.json',art)
        write(folder/'context.json',context)
        w,n=(1280,40) if small else [(3840,256),(2880,160)][i]
        args=[str(folder),'--series','Look','--width',str(w),'--spp',str(n),
            '--rounds','1','--audit','--sources',str(base/'sources'),'--full-recompute','--record-proof']
        t=time.perf_counter()
        proof.execute(proof.options(args),runtime)
        r=folder/'rounds'
        audit=read(r/'Look-audit.json')
        trace=read(r/'Look1.json')
        quality=read(r/'Look1-quality.json')
        if (audit['summary']['counts']['match']!=len(audit['rules']) or audit['scene_sha256']!=before['Plant.glb']
            or trace['retone'] or (trace['width'],trace['spp'])!=(w,n)
            or camera(orig)!=camera(read(folder/'shot.json'))):raise RuntimeError('Geometry, camera or output check failed')
        for a,b in [('.png','.png'),('-view.jpg','.jpg'),('-details.jpg','-detail.jpg')]:
            shutil.copyfile(r/('Look1'+a),out/(key+b))
        record['images'][key]=dict(png=sha(out/(key+'.png')),preview_sha256=sha(out/(key+'.jpg')),camera_fixed=True,
            checks=len(audit['rules']),trace=trace,quality=quality,elapsed_s=time.perf_counter()-t)
    if before!=locked(base):raise RuntimeError('Inputs changed')
    record.update(finish=now(),elapsed_s=time.perf_counter()-t0)
    write(out/'render.json',record)
    return record
if __name__=='__main__':
    import argparse
    p=argparse.ArgumentParser()
    p.add_argument("base",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("levels",help="One level for all, or material,plant,paving,light")
    p.add_argument("--full",action="store_true")
    p.add_argument('--profile',choices=['park'])
    a=p.parse_args()
    levels=[int(x) for x in a.levels.split(",")]
    if len(levels)==1:levels*=4
    if len(levels)!=4 or any(not 0<=x<=4 for x in levels):p.error("Expected levels in 0..4")
    make(a.base.resolve(),a.out.resolve(),dict(zip(CATEGORIES,levels)),not a.full,a.profile)

