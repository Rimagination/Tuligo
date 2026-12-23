"""Bounded geometry search. Never moves a camera or edits a reference."""
from copy import deepcopy
import math
from pathlib import Path
from tempfile import TemporaryDirectory

from ..modeling import model
from .glb import read_glb
from .inspect_scene import evaluate
from .reconstruction import project, projection_nodes
from .regions import measure


def _residual(row):
    """Provide a descent direction even when changing a parameter by less than a pixel."""
    if row['state']=='match':
        return 0.
    if 'match_fraction' in row:
        return 1-row['match_fraction']
    if 'actual_m' in row and 'expected_m' in row:
        actual,expected=row['actual_m'],row['expected_m']
        actual=actual if isinstance(actual,list) else [actual]
        expected=expected if isinstance(expected,list) else [expected]*len(actual)
        return sum(1. if a is None else abs(a-e)/max(abs(e),.001)
                   for a,e in zip(actual,expected) if e is not None)
    return 1.


def assess(scene, views, contract):
    nodes, ports=read_glb(Path(scene))
    def raster(view):
        return project(projection_nodes(nodes,view.projection),view.shot,view.mask.shape[::-1])
    return score(nodes,ports,contract,views,raster)


def score(nodes, ports, contract, views, raster):
    """Use identical rules and mask scores for in-memory trials and cold file checks."""
    audit=evaluate(nodes,ports,contract)
    failures=['rule/'+row['id'] for row in audit['rules'] if row['state']!='match']
    failures.extend('coverage/'+g.get('node',g.get('pattern','')) for g in audit['coverage']['gaps'])
    loss=sum(_residual(row) for row in audit['rules'])
    scores={}
    for view in views:
        projected,clipped=raster(view)
        iou,regions=measure(view.mask,projected,view.regions)
        scores[view.name]=dict(iou=iou,regions=regions,clipped=clipped)
        loss+=1-iou
        if clipped:
            failures.append('clipping/'+view.name)
        if iou<view.minimum:
            failures.append('silhouette/'+view.name)
        for rule,row in zip(view.regions,regions):
            if row['failed']:
                failures.append('region/'+view.name+'/'+row['id'])
            x,y,r,b=rule['box_xyxy']
            loss+=(row['missing_px']+row['excess_px'])/((r-x)*(b-y))
            loss+=(row.get('mean_error_px',0)+row.get('max_error_px',0))/max(r-x,b-y)
    return dict(failures=failures,loss=round(float(loss),12),views=scores)


def _slot(recipe, spec):
    parts=[p for p in recipe['parts'] if p['name']==spec['part']]
    path=spec['path']
    if (len(parts)!=1 or not isinstance(path,list) or not path
            or path[0] not in ('params','origin','rotation_deg','array','attach')
            or any(key in ('count','segments','subdivisions','steps') for key in path)):
        raise ValueError('Adjust a unique part and continuous geometry field only')
    obj=parts[0]
    for key in path[:-1]:
        obj=obj[key]
    value=obj[path[-1]]
    if (not all(type(n) in (int,float) and math.isfinite(n)
                for n in [spec['min'],value,spec['max'],spec['step']])
            or not spec['min']<=value<=spec['max'] or spec['min']>=spec['max'] or spec['step']<=0):
        raise ValueError('Supply a positive step and finite bounds enclosing the initial parameter')
    return obj,path[-1]


def _improves(candidate, best):
    # No fixing a profile by breaking a previously satisfied opening or another view.
    return (set(candidate['failures']) <= set(best['failures'])
            and (len(candidate['failures']),candidate['loss']) < (len(best['failures']),best['loss']))


def fit(recipe, adjust, rounds, views, contract, out):
    """Try both directions per variable. Halve steps on stalls, retain only improvements."""
    current=deepcopy(recipe)
    slots=[_slot(current,s) for s in adjust]
    if len({(id(obj),key) for obj,key in slots})!=len(slots):
        raise ValueError('Duplicate adjustable field')
    steps=[s['step'] for s in adjust]
    model(current,out/'initial.glb')
    best=initial=assess(out/'initial.glb',views,contract)
    trials=[]
    moves=[]
    with TemporaryDirectory(dir=out) as temp:
        for n in range(1,rounds+1):
            if not best['failures'] or not adjust:
                break
            changed=False
            for i,(obj,key) in enumerate(slots):
                spec=adjust[i]
                start=choice=obj[key]
                for delta in (-steps[i],steps[i]):
                    value=min(spec['max'],max(spec['min'],start+delta))
                    if value==start:
                        continue
                    candidate=Path(temp)/'trial.glb'
                    trial=dict(round=n,part=spec['part'],path=spec['path'],before=start,value=value)
                    trials.append(trial)
                    obj[key]=value
                    try:
                        model(current,candidate)
                        metrics=assess(candidate,views,contract)
                        trial.update(loss=metrics['loss'],failures=metrics['failures'])
                        if _improves(metrics,best):
                            best,choice=metrics,value
                    except ValueError as exc:
                        trial.update(rejected=str(exc))
                    finally:
                        candidate.unlink(missing_ok=True)
                obj[key]=choice
                if choice!=start:
                    changed=True
                    moves.append(dict(round=n,part=spec['part'],path=spec['path'],before=start,
                                      after=choice,loss=best['loss'],remaining=best['failures']))
                if not best['failures']:
                    break
            if not changed:
                steps=[step/2 for step in steps]
    stop='within_tolerances' if not best['failures'] else 'round_limit' if adjust else 'no_adjustable_fields'
    model(current,out/'model.glb')
    return current,dict(initial=initial,selected=best,moves=moves,trials=trials,stop=stop)
