"""Read back delivered triangles, test clearances, camera bounds, occlusion, generate plan and viewer."""
import itertools,base64,gzip,json,html,re
from pathlib import Path
import numpy as np
from tuligo.engine.glb import hit,contacts,read_glb
from tuligo.engine.arch_intake import write

def project(points,shot):
    eye=np.array(shot['eye_m'],float)
    look=shot['target_m']-eye
    look/=np.linalg.norm(look)
    right=np.cross(look,[0,0,1]);right/=np.linalg.norm(right)
    up=np.cross(right,look)
    v=(points-eye)@np.stack((right,-up,look),axis=1)
    if np.min(v[:,2])<=0:raise ValueError('Geometry behind eye')
    return .5+v[:,:2]/v[:,2:]*shot['lens_mm']/shot['sensor_mm']/[1,shot['height_ratio']]

def aim(corners,a,lift,fill=.796,ratio=.64):
    lo=corners.min(0);hi=corners.max(0);whd=hi-lo
    target=(lo+hi)/2
    a=np.radians(a)
    direction=np.array([np.sin(a),-np.cos(a),0])
    radius=max(whd[0],whd[2]*1.47,whd[1]*.72)
    eye=target+direction*(radius*1.72+.46*whd[1])
    eye[2]=lift*whd[2]
    shot=dict(eye_m=eye.tolist(),target_m=target.tolist(),lens_mm=46.,sensor_mm=36,height_ratio=ratio,
        azimuth_deg=-128 if a==0 else -56,elevation_deg=32,sun_from_right=False,context='context.json')
    history=[]
    for _ in range(5):
        uv=project(corners,shot)
        low=uv.min(0);high=uv.max(0)
        mid=(low+high)*.5
        history.append(dict(bounds=[*low,*high],lens_mm=shot['lens_mm'],target_m=shot['target_m']))
        if max(abs(mid-.5))<.006 and abs(max(high-low)-fill)<.009:break
        scale=np.linalg.norm(eye-target)*36/shot['lens_mm']
        target+=scale*np.array([np.cos(a)*(mid[0]-.5),np.sin(a)*(mid[0]-.5),-ratio*(mid[1]-.5)])
        shot.update(target_m=target.tolist(),lens_mm=shot['lens_mm']*fill/max(high-low))
    uv=project(corners,shot)
    if uv.min()<.029 or uv.max()>.971:raise ValueError('Unsafe camera crop')
    return shot,history

def clearances(mesh,bounds,pairs):
    failures=[]
    for a,b in pairs:
        lo,hi=bounds[a];l,h=bounds[b]
        if np.all(np.minimum(h,hi)-np.maximum(l,lo)>.0001):
            count=contacts(mesh[a][0],mesh[b][0])
            if count or np.all((lo<=l)&(hi>=h)) or np.all((l<=lo)&(h>=hi)):
                failures.append(dict(a=a,b=b,contacts=count))
    return failures

def visibility(shot,mesh,bounds,names):
    eye=np.array(shot['eye_m'])
    rows={}
    for name in names:
        lo,hi=bounds[name]
        occluders=[]
        for f in [.22,.50,.78]:
            pt=(lo+hi)*.5;pt[2]=lo[2]+f*(hi[2]-lo[2])
            if name.startswith('Portal'):pt[1]=lo[1]+.08
            _,max_t=hit(mesh[name][0],eye,pt)
            if max_t is None:max_t=float(np.linalg.norm(pt-eye))
            nearest=None
            for key,(l,h) in bounds.items():
                if key==name:continue
                delta=pt-eye
                alpha=(np.stack([l,h])-eye)/np.where(abs(delta)<1e-10,1e-10,delta)
                if max(0,alpha.min(0).max())>min(1,alpha.max(0).min()):continue
                _,t=hit(mesh[key][0],eye,pt)
                if t is not None and t<max_t-.004:nearest=key;max_t=t
            occluders.append(nearest)
        rows[name]=occluders
    return rows

def sheet(bounds,dest):
    # Orthographic bounding boxes are diagnostic only. Do not mistake them for elevations.
    out=['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1300 490"><rect width="1300" height="490" fill="#fafaf8"/>']
    allpoints=np.vstack(list(bounds.values()))
    for j,(x,y,title) in enumerate([(0,1,'PLAN'),(0,2,'FRONT'),(1,2,'SIDE')]):
        cen=(allpoints.min(0)+allpoints.max(0))/2
        k=376/max(np.ptp(allpoints,axis=0)[[x,y]])
        cx=220+j*431
        out.append(f'<text x="{cx}" y="34" font-family="sans-serif" font-size="16" fill="#24433a" text-anchor="middle">{title}  /  NODE BOUNDS</text>')
        for key,(lo,hi) in bounds.items():
            u,v=(lo-cen)*k,(hi-cen)*k
            color='#bd5823' if key.startswith('Portal') else '#296358'
            out.append(f'<rect x="{cx+u[x]}" y="{250-v[y]}" width="{v[x]-u[x]}" height="{v[y]-u[y]}" stroke="{color}" stroke-width=".8" fill="{color}" fill-opacity=".055"><title>{html.escape(key)}</title></rect>')
    dest.write_text(''.join(out)+'</svg>','utf-8')

def inspect(out,q,settings):
    mesh,_=read_glb(out/'Building.glb')
    bounds={k:np.stack([t.reshape(-1,3).min(0),t.reshape(-1,3).max(0)]) for k,(t,_) in mesh.items()}
    corners=np.vstack([np.array(list(itertools.product(*b.T))) for b in bounds.values()])
    extent=np.ptp(corners,axis=0)
    if 'envelope_m' in settings and not np.allclose(extent,settings['envelope_m'],atol=.002,rtol=0):
        report=dict(expected_m=settings['envelope_m'],actual_m=extent.tolist(),extremes={})
        for axis,k in enumerate('xyz'):
            report['extremes'][k]=[min(bounds,key=lambda key:bounds[key][0,axis]),
                                    max(bounds,key=lambda key:bounds[key][1,axis])]
        write(out/'envelope-failure.json',report)
        raise ValueError('External envelope, including trim, differs: '+str(extent))
    sheet(bounds,out/'bounds.svg')
    columns=[k for k in mesh if re.fullmatch(r'(Front|East|West|Rear)\d+',k)]
    portals=[k for k in mesh if k.startswith('Portal')]
    pairs=list(itertools.combinations(columns,2))+list(itertools.product(columns,['Core']+portals))
    pairs.extend(itertools.product(portals,['BandFront','BandRear','Ceiling']))
    problems=clearances(mesh,bounds,pairs+settings.get('forbid',[]))
    # Measure lower shaft rings only. Exclude the mouldings and the capital.
    diameters={}
    for key in columns:
        pts=mesh[key][0].reshape(-1,3)
        base=q['deck']+(.315*q['diameter'] if q['order']=='ionic' else 0)
        ring=pts[abs(pts[:,2]-base)<.0001]
        if q['order']=='ionic' and len(ring):
            ring=ring[np.linalg.norm(ring[:,:2]-np.mean(bounds[key],axis=0)[:2],axis=1)<q['diameter']*.505]
        if not len(ring):raise ValueError('No shaft base '+key)
        diameter=float(np.ptp(ring[:,0]))
        diameters[key]=diameter
        if abs(diameter-q['diameter'])>.002:problems.append(dict(shaft=key,measured=diameter))
    report=dict(envelope_m=extent.tolist(),shaft_diameters_m=diameters,forbidden_overlaps=problems,checked_pairs=len(pairs)+len(settings.get('forbid',[])),cameras={},warnings=[])
    shots={}
    for key,angle,lift in [('Front',0,.122),('Corner',settings.get('angle',33),.51)]:
        shot,history=aim(corners,angle,lift,settings.get('fill',.796),settings.get('ratio',.64))
        names=[k for k in columns if k.startswith('Front') or key=='Corner' and k.startswith('East')]+[p for p in portals if p.startswith('PortalFront')]
        def assess(camera):
            rows=visibility(camera,mesh,bounds,names)
            hidden=[k for k,mask in rows.items() if all(mask)]
            return rows,hidden,sum(x is not None for mask in rows.values() for x in mask)
        rows,hidden,partial=assess(shot)
        trials=[dict(angle=angle,hidden=hidden,blocked=partial)]
        if key=='Corner' and hidden and not settings.get('lock_angle'):
            for offset in [-5,5,-10,10,-15,15]:
                if not 14<=angle+offset<=67:continue
                other,adjust=aim(corners,angle+offset,lift,settings.get('fill',.796),settings.get('ratio',.64))
                flags,covered,n=assess(other)
                trials.append(dict(angle=angle+offset,hidden=covered,blocked=n))
                if (len(covered),n)<(len(hidden),partial):
                    shot,history,rows,hidden,partial=other,adjust,flags,covered,n
                if not hidden:break
        if hidden:report['warnings'].append(dict(camera=key,fully_blocked_samples=hidden))
        uv=project(corners,shot)
        report['cameras'][key]=dict(azimuth_trials=trials,framing=history,bounds=[*uv.min(0),*uv.max(0)],sample_blockers=rows)
        shots[key]=shot
    write(out/'sightlines.json',report)
    if problems:raise ValueError('Geometric review failed. See sightlines.json')
    return shots,corners,report

def viewer(out,model,title,corners,stats):
    lo=corners.min(0);hi=corners.max(0)
    w,l,h=hi-lo
    cx,cy,cz=(lo+hi)*.5
    template=Path(__file__).with_name('arch_view.html').read_text('utf-8-sig')
    places=[[0,.005,h*1.54,w*1.29],[.575,.339,(h+.335*l+.19*w)*1.39,(w*.85+l*.55)*1.23],
            [1.570796,.005,h*1.54,l*1.28],[0,1.570796,l*1.49,w*1.29]]
    data={'TITLE':html.escape(title),'SIZE':f'外包尺寸 {w:.2f} × {l:.2f} × {h:.2f} m',
          'STATS':f"{stats['nodes']} 个节点　{stats['triangles']:,} 个三角面",
          'CENTER':f'{cx:.6f},{cz:.6f},{-cy:.6f}','PLACES':json.dumps(places),
          'DEPTH':f'{(w+l+h)*2:.3f}','PACKED':base64.b64encode(gzip.compress(model.read_bytes(),3,mtime=0)).decode()}
    out.write_text(re.sub(r'__([A-Z]+)__',lambda m:data[m[1]],template),'utf-8')

