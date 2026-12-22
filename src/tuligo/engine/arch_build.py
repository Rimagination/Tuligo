"""A peristyle envelope composer. Inputs to solve() are metres, not GLB bounds."""
import subprocess
from math import pi,cos,sin
import numpy as np
from tuligo.engine.arch_parts import (column,portal,stairs,pediment,cornice,dome,box,beam,prism,
    cap,stone,pave,recess,ivory,trim,accent,terra,tile,bronze,disc,gold,joint)
from tuligo.engine import arch_mesh as g
from tuligo.engine.glb import read_glb
from tuligo.engine.arch_constraints import validate_ring

def solve(v):
    fields='width length height deck column_h diameter nx ny'.split()
    if not all(isinstance(v[k],(float,int)) and 0<v[k]<1000 for k in fields):raise ValueError('Invalid dimensions')
    w,l,h,b,ch,d,n,m=(v[k] for k in fields)
    defaults=dict(order='doric',flutes=20,steps=3,plinth_step=.42,inset=.79*d,roof='gable',
        entablature=ch*.244,cell_width=w*.679,cell_length=l*.632,cell_offset=0,doors=1,arched=False,
        door_width=d*1.59,door_height=ch*.695,approach=0,approach_width=w*.788,approach_steps=14,
        open_bay=False,back_doors=0,panels=True,frieze=True,slope_material='tile',roof_setback=.092*w,
        dome_radius=.36*w,dome_rise=.22*w)
    unknown=set(v)-set(fields)-set(defaults)
    if unknown:raise ValueError('Unknown parameter(s) '+str(unknown))
    q={**defaults,**v}
    if q['order']=='plain' and 'flutes' not in v:q['flutes']=0
    for k in ('steps','nx','ny','flutes','doors','back_doors','approach_steps'):
        if int(q[k])!=q[k] or not 0<=q[k]<=96:raise ValueError(k)
        q[k]=int(q[k])
    if min(n,m)<2 or min(q['steps'],q['approach_steps'])<1:raise ValueError('Invalid repeat count')
    if not all(np.isfinite(a) for a in q.values() if isinstance(a,(float,int))):raise ValueError('Non-finite')
    if q['flutes']%2:raise ValueError('Paired flute count required')
    if q['order'] not in ('ionic','doric','plain') or q['slope_material'] not in ('tile','stone'):raise ValueError('Material or order')
    if q['approach']<0 or q['plinth_step']<0:raise ValueError('Negative plinth offset')
    E=q['entablature'];i=q['inset']
    q.update(x_pitch=(w-2*i)/(n-1),y_pitch=(l-2*i)/(m-1),head=b+ch,roof_z=b+ch+E)
    validate_ring(q)
    if min(q['cell_width'],q['cell_length'],E)<=0:raise ValueError('Invalid height budget or core')
    if q['cell_width']>=w or q['cell_length']+2*abs(q['cell_offset'])>=l:raise ValueError('Core outside colonnade')
    if q['roof']=='dome' and 2*q['dome_radius']>min(w,l)-2*q['roof_setback']:raise ValueError('Dome support')
    if q['roof'] not in ('gable','attic','dome'):raise ValueError('Unsupported roof type')
    return q

def grid(q):
    x=np.linspace(-q['width']/2+q['inset'],q['width']/2-q['inset'],q['nx'])
    y=np.linspace(-q['length']/2+q['inset'],q['length']/2-q['inset'],q['ny'])
    for k,t in enumerate(x):
        yield 'Front'+str(k),t,y[0]
        yield 'Rear'+str(k),t,y[-1]
    for k,t in enumerate(y[1:-1],1):
        yield 'East'+str(k),x[-1],t
        yield 'West'+str(k),x[0],t

def checks(v,q,extra):
    rows=[]
    def rule(key,kind,**params):
        rows.append(dict(id=key,kind=kind,tol_m=.002,source='Brief and referenced dimensions / '+key,**params))
    w,l,h,b,H,d,n,m=[v[k] for k in 'width length height deck column_h diameter nx ny'.split()]
    rule('Deck','size',mesh='Deck',xyz_m=[w,l,None])
    rule('Datum','level',mesh='Deck',z_m=b)
    rule('Crown','level',mesh='Crown',z_m=h)
    rule('Core','size',mesh='Core',xyz_m=[q['cell_width'],q['cell_length'],H])
    rule('CoreCenter','position',mesh='Core',xyz_m=[0,q['cell_offset'],b+H/2])
    rule('Total','count',pattern='(?:Front|Rear|East|West)[0-9]+',expected=2*(n+m)-4)
    for id in ['Front','Rear','East','West']:
        full=id in ['Front','Rear']
        rule('Count'+id,'count',pattern=id+'[0-9]+',expected=n if full else m-2)
        side='0' if id=='West' else str(int(n)-1)
        names=([id+str(j) for j in range(int(n))] if full else
            ['Front'+side]+[id+str(j) for j in range(1,int(m)-1)]+['Rear'+side])
        rule('Pitch'+id,'row',ordered=names,pitch_m=q['x_pitch' if full else 'y_pitch'])
        for key in [names[0],names[-1]]:
            if not full:continue
            rule('Top'+key,'level',mesh=key,z_m=b+H)
            rule('Base'+key,'level',mesh=key,face='bottom',z_m=b)
        rule('Beam'+id,'level',mesh='Band'+id,z_m=q['roof_z'])
    rule('FocalShape','size',mesh='Front0',xyz_m=[None,None,H])
    rule('Entrances','count',pattern='PortalFront[0-9]+',expected=q['doors'])
    for key in ['Deck','Core','Front0','Crown']:
        rule('ID'+key,'metadata',mesh=key,expect={'aec_id':key})
    if q['roof']=='gable':
        for key in ['SouthGable','NorthGable']:rule('Ridge'+key,'level',mesh=key,z_m=h)
    return dict(metres_per_unit=1,frame='m / Z up, ground = 0, front faces -Y',rules=rows+extra)

def assembly(q,out):
    g.reset()
    w,l,b,h,H,d,n,m=(q[k] for k in 'width length deck height column_h diameter nx ny'.split())
    step=q['plinth_step'];cnt=q['steps'];by=q['cell_offset']
    W,L=q['cell_width'],q['cell_length']
    a=q['head'];r=q['roof_z'];E=q['entablature']
    # Sculta emits distinct solids. Further detail never replaces the measured nodes.
    blocks={'Deck':(w,l,b/cnt,0.,0.,b-b/cnt,pave),'Core':(W,L,H,0.,by,b,stone),
        'Ceiling':(w-.25,l-.25,E*.832,0.,0.,a+.031,cap)}
    for j in range(1,cnt):
        blocks['Bed'+str(j)]=(w+step*j*2,l+step*j*2,b/cnt,0.,0.,b-(j+1)*b/cnt,pave)
    script=out/'model.sculta'
    script.write_text(''.join(f'{name} = box({sx:.7f},{sy:.7f},{sz:.7f},z0={z:.7f}) | move({x:.7f},{y:.7f},0)\n'
        for name,(sx,sy,sz,x,y,z,mat) in blocks.items()),'ascii')
    p=subprocess.run(['sculta','eval','--scene','--out','blocks.glb',script.name],cwd=out,capture_output=True)
    (out/'sculta.log').write_bytes(p.stdout+p.stderr)
    p.check_returncode()
    solids,_=read_glb(out/'blocks.glb')
    if set(blocks)!=set(solids):raise ValueError('Unmatched Sculta solids')
    for name,(t,_) in solids.items():
        g.group(name,'Volume','layout.json / '+name,'derived')
        g.add(blocks[name][-1],t)
    for name,x,y in grid(q):
        column(name,x,y,b,H,d,q['order'],q['flutes'],'layout.json / grid and column schedule')
    for i,(side,span,depth,num) in enumerate([('Front',w,l,n),('East',l,w,m),('Rear',w,l,n),('West',l,w,m)]):
        g.local(i*pi/2)
        y=-depth/2
        cornice('Band'+side,span,y,a,E,num-1,q['frieze'])
        g.group('BaseTrim'+side)
        for j in range(cnt):
            t=b/cnt
            z=b-t*j
            flush=j==cnt-1
            box(cap,0,y-j*step+(.041 if flush else 0),z-min(.044,t*.16),span+step*j*2+(0 if flush else .055),.082,min(.088,t*.32))
            for x in np.arange(-span/2-j*step+1.03+(j%2)*.643,span/2+j*step,1.491):
                box(recess,x,y-j*step+(.0055 if flush else -.004),z-.5*t,.009,.011,.995*t)
        s,dep=(W,L) if i%2==0 else (L,W)
        g.local(i*pi/2,0,by)
        yy=-dep/2-.006
        g.group('Ashlar'+side)
        for z,t,ext in [(b+.109,.218,.12),(b+.319,.203,.072),(b+.587,.315,.051),(a-.385,.119,.154),(a-.159,.26,.207)]:
            box(cap,0,yy,z,s+ext*2,ext*2,t)
        if q['panels']:
            for j,z in enumerate(np.arange(b+.751,a-.49,.687)):
                box(recess,0,yy,z,s,.016,.009)
                for x in np.arange(-s/2+1.06+(j%2)*.828,s/2,1.694):
                    box(recess,x,yy,z-.343,.009,.016,.682)
        if i%2==0:
            doors=q['doors'] if i==0 else q['back_doors']
            for j in range(doors):
                x=(j-(doors-1)*.5)*s/(doors+1)
                portal('Portal'+side+str(j),x,yy-.234,b,q['door_width'],q['door_height'],q['arched'],q['open_bay'])
    g.local()
    g.group('Coffers')
    for x in np.linspace(-w/2+q['inset'],w/2-q['inset'],n*2-1):
        box(ivory,x,0,a+.015,.144,l-.37,.142)
    for y in np.linspace(-l/2+q['inset'],l/2-q['inset'],m*2-1):
        box(ivory,0,y,a+.015,w-.38,.135,.129)
    if q['approach']>0:
        stairs('Approach',q['approach_width'],q['approach'],0,b,-l/2-q['approach'],q['approach_steps'])
    g.group('Crown','Roof','layout.json / height','derived')
    if q['roof']=='gable':
        prism(tile if q['slope_material']=='tile' else cap,[(-w/2,r-.03),(w/2,r-.03),(0,h)],-l/2,l/2)
        g.group('StandingSeams')
        for sign in (-1,1):
            for x in np.arange(.108,w/2,.276):
                z=h-(h-r+.03)*x*2/w
                box(terra if q['slope_material']=='tile' else recess,x*sign,0,min(h-.063,z),.045,l,.085)
        for angle,k in [(0,'SouthGable'),(pi,'NorthGable')]:
            g.local(angle)
            pediment(k,w+.133,-l/2-.149,r,h-r)
        g.local()
    else:
        inset=q['roof_setback'];top=h if q['roof']=='attic' else h-q['dome_rise']
        if top<=r or w<=2*inset or l<=2*inset:raise ValueError('Roof clearance')
        box(stone,0,0,(top+r)/2-.035,w-2*inset,l-2*inset,top-r+.07)
        if q['roof']=='dome':
            g.parts['Drum']=g.parts.pop('Crown')
            g.info.pop('Crown')
            g.group('Drum','Drum')
            dome('Crown',0,0,top,q['dome_radius'],q['dome_rise'])
        g.group('AtticTrim')
        box(trim,0,0,r-.056,w,l,.105)
        for z,t,v in [(top-.094,.188,.226),(top-.281,.11,.172),(r+.193,.386,.144)]:
            box(ivory,0,0,z,w-2*inset+v,l-2*inset+v,t)
        for i,(span,dep) in enumerate([(w,l),(l,w)]*2):
            g.local(i*pi/2)
            for x in np.linspace(-span/2+inset+.431,span/2-inset-.431,max(2,round((span-2*inset)/2.3))):
                box(cap,x,-dep/2+inset,(r+top)/2,.284,.158,top-r)
            g.local()
    return g.export(out/'Building.glb')

