"""Audit a static GLB against a measurement contract in engineering metres."""
import sys,json,math,re,hashlib
from pathlib import Path
from tuligo.engine.glb import read_glb,hit,contacts
import numpy as np

def evaluate(nodes, ports, cfg):
    """Run the same measurement contract in an inspection or a geometry trial."""
    if not math.isclose(float(cfg["metres_per_unit"]),1.):raise ValueError("GLB must be in metres")
    cache={}
    def tree(name):return nodes[name][0]
    def bounds(name):
        if name not in cache:
            coords=tree(name).reshape(-1,3)
            cache[name]=coords.min(0),coords.max(0)
        return cache[name]
    def center(name):
        lo,hi=bounds(name)
        return (lo+hi)*.5
    def vlist(p):
        return [round(float(v),5) for v in p]
    def measure(r):
        kind=r['kind']
        tol=float(r.get('tol_m',0))
        if not math.isfinite(tol) or tol<0:raise ValueError('tol_m')
        if kind=='position':
            lo,hi=bounds(r['mesh'])
            pt={'center':(hi+lo)/2,'min':lo,'max':hi}[r.get('anchor','center')]
            expect=r['xyz_m']
            if len(expect)!=3 or all(v is None for v in expect):raise ValueError('xyz_m')
            return all(abs(x-v)<=tol for x,v in zip(pt,expect) if v is not None),dict(actual_m=vlist(pt),expected_m=expect)
        if kind=='level':
            z=bounds(r['mesh'])[{'bottom':0,'top':1}[r.get('face','top')]][2]
            return abs(z-r['z_m'])<=tol,dict(actual_m=round(z,6),expected_m=r['z_m'])
        if kind=='count':
            pattern=re.compile(r['pattern'])
            names=sorted(name for name in nodes if pattern.fullmatch(name))
            return len(names)==r['expected'],dict(actual=len(names),expected=r['expected'],names=names)
        if kind=='gap':
            ix={'x':0,'y':1,'z':2}[r['axis'].lower()]
            gap=bounds(r['b'])[0][ix]-bounds(r['a'])[1][ix]
            return abs(gap-r['gap_m'])<=tol,dict(actual_m=round(gap,6),expected_m=r['gap_m'])
        if kind=='ports':
            p,q=[ports[r[k]] for k in ('a','b')]
            if r['a']==r['b']:raise ValueError('two distinct reference points required')
            dist=np.linalg.norm(p-q)
            return abs(dist-r.get('distance_m',0))<=tol,dict(actual_m=round(dist,6),expected_m=r.get('distance_m',0))
        if kind=='intersect':
            if r['a']==r['b'] or not isinstance(r['expected'],bool):raise ValueError('two distinct meshes and Boolean expected')
            overlaps=contacts(tree(r['a']),tree(r['b']))
            return bool(overlaps)==r['expected'],dict(face_pairs=overlaps,expected_contact=r['expected'])
        if kind=='radial':
            origin=np.asarray(r['center_m'],float)
            angles=np.asarray(r['angles_deg'],float)
            radius=float(r['radius_m'])
            if (origin.shape!=(3,) or not np.isfinite(origin).all() or angles.ndim!=1
                    or not 1<=len(angles)<=720 or not np.isfinite(angles).all()
                    or not math.isfinite(radius) or radius<=0):
                raise ValueError('Expected a finite center, positive radius and 1..720 angles')
            lo,hi=bounds(r['mesh'])
            reach=float(np.linalg.norm(np.maximum(abs(lo-origin),abs(hi-origin))))+1
            radii=[]
            for a in np.deg2rad(angles):
                start=origin+reach*np.array([np.cos(a),np.sin(a),0.])
                _,dist=hit(tree(r['mesh']),start,origin)
                radii.append(None if dist is None else reach-dist)
            return all(v is not None and abs(v-radius)<=tol for v in radii),dict(actual_m=radii,expected_m=radius)
        if kind=='grid':
            from .sections import grid
            return grid(nodes,r)
        if kind=='ray':
            a,b=np.asarray(r['start_m']),np.asarray(r['end_m'])
            if len(a)!=3 or len(b)!=3 or np.linalg.norm(b-a)<=0 or not isinstance(r['expected'],bool):raise ValueError('invalid segment/expectation')
            p,distance=hit(tree(r['mesh']),a,b)
            return (p is not None)==r['expected'],dict(first_hit_m=vlist(p) if p is not None else None,distance_m=round(distance,6) if p is not None else None)
        if kind=='metadata':
            ob=nodes[r['mesh']][1]
            values={k:str(ob.get(k,'')).strip() for k in ('aec_id','aec_class','aec_source','aec_state')}
            ok=all(values.values()) and values['aec_state'] in ('documented','derived','assumed','conflict')
            return ok and all(values[k]==v for k,v in r.get('expect',{}).items()),dict(fields=values)
        if kind=='size':
            lo,hi=bounds(r['mesh'])
            expect=r['xyz_m']
            if len(expect)!=3 or not any(v is not None for v in expect):raise ValueError('specify one or more axes')
            ok=all(abs(b-a-e)<=tol for a,b,e in zip(lo,hi,expect) if e is not None)
            return ok,dict(actual_m=vlist(hi-lo),expected_m=expect)
        if kind=='ring':
            match=re.compile(r['pattern']).fullmatch
            names=sorted(n for n in nodes if match(n))
            origin=np.asarray(r['center_xy_m'],float)
            radius=float(r['radius_m'])
            count=r['expected']
            if (origin.shape!=(2,) or not np.isfinite(origin).all() or type(count) is not int or
                    count<3 or not math.isfinite(radius) or radius<=0):
                raise ValueError('Supply a center, positive radius and expected count >= 3')
            if not names:
                return False,dict(actual=0,expected=count,names=[])
            xy=np.array([center(n)[:2]-origin for n in names])
            angles=np.arctan2(xy[:,1],xy[:,0])
            order=angles.argsort()
            step=np.diff(np.r_[angles[order],angles[order[0]]+math.tau])*radius
            radii=np.linalg.norm(xy[order],axis=1)
            pitch=math.tau*radius/count
            ok=len(names)==count and max(abs(radii-radius))<=tol and max(abs(step-pitch))<=tol
            return bool(ok),dict(actual=len(names),expected=count,names=[names[j] for j in order],
                                 radii_m=vlist(radii),steps_m=vlist(step),pitch_m=pitch)
        if kind=='row':
            names=r['ordered']
            if len(set(names))!=len(names) or len(names)<2:raise ValueError('distinct ordered meshes required')
            pts=[center(n)[:2] for n in names]
            axis=pts[-1]-pts[0]
            span=np.linalg.norm(axis)
            if span<1.e-7:raise ValueError('coincident ends')
            axis/=span
            offset=max(abs(axis[0]*(p[1]-pts[0][1])-axis[1]*(p[0]-pts[0][0])) for p in pts)
            steps=[np.linalg.norm(q-p) for p,q in zip(pts,pts[1:])]
            ok=offset<=tol and all(abs(x-r['pitch_m'])<=tol for x in steps) and all((q-p).dot(axis)>0 for p,q in zip(pts,pts[1:]))
            return ok,dict(centers_m=[vlist(p) for p in pts],steps_m=vlist(steps),pitch_m=r['pitch_m'],span_m=round(span,5),max_offset_m=round(offset,5))
        if kind=='void':
            x,y=center(r['at'])[:2] if isinstance(r['at'],str) else r['at']
            z1,z0=r['top_m'],r['bottom_m']
            if z1<=z0:raise ValueError('top_m must exceed bottom_m')
            p,distance=hit(tree(r['obstacle']),[x,y,z1],[x,y,z0])
            return p is None,dict(sample_xy_m=vlist([x,y]),first_hit_z_m=round(p[2],5) if p is not None else None)
        if kind=='prism':
            # Gross upper check for non-overlapping horizontal surfaces over flat floors.
            rows=[];seen=set()
            for water,slab in r['pairs']:
                if water in seen:raise ValueError('duplicate surface')
                seen.add(water)
                tri=tree(water);z=tri[:,:,2].max();h=z-bounds(slab)[1][2]
                if h<=0:raise ValueError("non-positive depth")
                faces=tri[np.max(abs(tri[:,:,2]-z),axis=1)<1.e-4]
                area=float(abs(np.cross(faces[:,1]-faces[:,0],faces[:,2]-faces[:,0])[:,2]).sum()*.5)
                if area<=.00001:raise ValueError('no flat top')
                rows.append(dict(water=water,area_m2=round(area,5),depth_m=round(h,5),gross_m3=round(area*h,5)))
            gross=sum(k['gross_m3'] for k in rows)
            if not rows or r['target_m3']<=0 or not r.get('flat_verified'):raise ValueError('supply a positive target and verify flat floors and unique surfaces')
            tolerance=r.get('tol_m3',0)
            if tolerance<0:raise ValueError('negative tolerance')
            return abs(gross-r['target_m3'])<=tolerance,dict(gross_m3=round(gross,5),target_m3=r['target_m3'],terms=rows)
        if kind=='coplanar':
            names=r['meshes']
            if len(set(names))!=len(names) or len(names)<2:raise ValueError('two or more distinct meshes')
            axis={'x':0,'y':1,'z':2}[r['axis']]
            side={'min':0,'max':1}[r['side']]
            levels=[bounds(n)[side][axis] for n in names]
            spread=max(levels)-min(levels)
            return spread<=tol,dict(actual_m=vlist(levels),spread_m=float(spread))
        if kind=='bevel':
            axes=r['axes']
            if len(axes)!=2 or len(set(axes))!=2:raise ValueError('two distinct axes required')
            u,v=['xyz'.index(ax) for ax in axes]
            side1,side2=[{'min':0,'max':1}[k] for k in r['sides']]
            k=3-u-v
            t=r['at']
            low,high=bounds(r['mesh'])
            size=high-low
            d=r['leg_m']
            if not (0<t<1 and 0<d<=min(size[u],size[v])+max(size[u],size[v])*1e-6):raise ValueError('invalid fraction or bevel leg')
            corner=low.copy()
            corner[k]+=size[k]*t
            corner[u]+=side1*size[u];corner[v]+=side2*size[v]
            actual=[]
            for fraction in (0.2,0.5,0.8):
                start=corner.copy()
                start[u]+=(1-2*side1)*d*fraction
                end=start.copy()
                end[v]+=(1-2*side2)*size[v]
                start[v]-=(1-2*side2)*d
                _,dist=hit(tree(r['mesh']),start,end)
                actual.append(None if dist is None else dist-d+fraction*d)
            return all(n is not None and abs(n-d)<=tol for n in actual),dict(actual_m=actual,expected_m=d)
        if kind=='surface':
            up,down=[bounds(r[k])[1][2]+float(r['datum_m']) for k in ('from','to')]
            return down<=up+tol,dict(up_m=round(up,5),down_m=round(down,5),rise_m=round(down-up,5))
        raise ValueError('unsupported rule: '+kind)

    rules=cfg['rules']
    if not rules or len(set(r['id'] for r in rules))!=len(rules):raise ValueError('declare non-empty unique rules')
    rows=[]
    for r in rules:
        if not r['source'].strip():raise ValueError("missing source: "+r['id'])
        try:
            ok,values=measure(r)
            state='match' if ok else ('review' if r['kind'] in ('surface','prism') or r.get("advisory") else 'mismatch')
        except (KeyError,IndexError,TypeError,ValueError,RuntimeError,ZeroDivisionError,re.error) as e:
            from .examples import RULES
            kind=r.get('kind','')
            tip="tuligo inspect --example "+kind if kind in RULES else "tuligo inspect --schema"
            state,values='unmeasured',{'error':str(e),'hint':tip}
        rows.append({'id':r['id'],'state':state,**values,'rule':r})
    missing=[]
    counts={k:sum(r['state']==k for r in rows) for k in ('match','mismatch','review','unmeasured')}
    summary={'counts':counts,'missing_image_files':len(missing),'scene_objects':len(nodes),'frame':cfg.get('frame')}
    from .coverage import coverage
    summary['coverage'], detail = coverage(nodes, rows, cfg.get('coverage', []))
    return dict(summary=summary,coverage=detail,reader='static GLB 2.0',metres_per_unit=1.,missing=missing,rules=rows)


def inspect(scene_path, spec_path, out_path, *, summary_out=None, limit=4):
    """Fresh, isolated geometry and rule state for each view."""
    if out_path.exists():raise FileExistsError('use a new report name')
    cfg=json.loads(spec_path.read_text("utf-8-sig"))
    def fingerprint(path):
        with path.open('rb') as stream:return hashlib.file_digest(stream,"sha256").hexdigest()
    result=evaluate(*read_glb(scene_path),cfg)
    result.update(scene=scene_path.name,scene_sha256=fingerprint(scene_path),contract_sha256=fingerprint(spec_path))
    summary,rows=result['summary'],result['rules']
    out_path.parent.mkdir(parents=True,exist_ok=True)
    out_path.write_text(json.dumps(result,ensure_ascii=False,indent=2,allow_nan=False,default=lambda n:n.item())+'\n','utf8')
    if summary_out is not None:
        from .diagnostics import summarize
        summary_out.update(summarize(result,limit),measured_contract=result['contract_sha256'])
    print('STUDIO',json.dumps(summary,ensure_ascii=False))
    for row in [row for row in rows if row['state']!='match'][:8]:
        print(row['id'],row['state'],{k:v for k,v in row.items() if k not in ['rule','id','state','centers_m']})
    if summary['counts']['match']!=len(rows) or result['missing'] or result['coverage']['gaps']:
        return 2

    return 0


if __name__=='__main__':
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('scene','rules','report'):
        parser.add_argument(name,type=Path)
    opts=parser.parse_args()
    raise SystemExit(inspect(opts.scene.resolve(),opts.rules.resolve(),opts.report.resolve()))
