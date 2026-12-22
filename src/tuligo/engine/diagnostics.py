"""Generator-independent projections. No changes to the source model or full report."""
import json
from pathlib import Path


class DesignError(ValueError):
    def __init__(self, code, hint, **details):
        super().__init__(hint)
        self.issue = dict(code=code, hint=hint, **details)


def limit_size(count):
    if type(count) is not int or not 1 <= count <= 100:
        raise ValueError('limit must be between 1 and 100')
    return count


def inventory(scene):
    import numpy as np
    from .glb import read_glb
    nodes, _ = read_glb(scene,indexed=True)
    bounds = []
    triangles = 0
    for vertices,_ in nodes.values():
        coords = vertices.reshape(-1,3)
        bounds.extend((coords.min(axis=0),coords.max(axis=0)))
        triangles += len(vertices)
    return dict(status='inventory', passed=None, objects=len(nodes), triangles=triangles,
                size_xyz_m=np.ptp(bounds,axis=0).round(6).tolist(), frame='Z-up, world axes')


def compact(row):
    r = row['rule']
    item = dict(id=row['id'],state=row['state'],kind=r.get('kind'))
    for key in ('mesh','a','b','from','to','obstacle','tol_m','tol_m3','source'):
        if key in r:
            item[key] = r[key]
    for key in ('actual','expected','actual_m','expected_m','error','rise_m','face_pairs',
                'expected_contact','gross_m3','target_m3','first_hit_z_m','max_offset_m','pitch_m','hint','spread_m',
                'samples','mismatches','expected_hit','match_fraction'):
        if key in row:
            item[key] = row[key]
    return item


def summarize(doc, limit=4):
    # Never let a review item displace a blocking failure.
    gaps = doc.get('coverage', {}).get('gaps', [])
    if not gaps and doc['summary']['counts']['match'] == len(doc['rules']):
        return dict(summary=doc['summary'])
    issues = []
    for state in ('unmeasured','mismatch','review'):
        for row in doc['rules']:
            if row['state'] == state:
                issues.append(compact(row))
                if len(issues) == limit:
                    break
        if len(issues) == limit:
            break
    issues.extend(dict(kind='coverage', state='unmeasured', **g) for g in gaps[:limit-len(issues)])
    total = sum(v for k,v in doc['summary']['counts'].items() if k!='match') + len(gaps)
    result = dict(summary=doc['summary'])
    if issues:
        result.update(issues=issues, omitted=total-len(issues))
    return result


def report(path, *, rule=None, limit=4):
    """Read the prior measurement. Deliberately no current acceptance claim."""
    doc = json.loads(Path(path).read_bytes())
    result = dict(snapshot=True, scene_sha256=doc['scene_sha256'],contract_sha256=doc['contract_sha256'])
    if rule is not None:
        rows = [r for r in doc['rules'] if r['id']==rule]
        if len(rows)!=1:
            raise ValueError('Expected an existing unique rule ID')
        result['record']=rows[0]
    else:
        result.update(summarize(doc,limit_size(limit)))
    return result


def inspect(scene, rules=None, report=None, *, limit=4, lock=None, sources=None):
    from .inspect_scene import inspect as measure
    limit_size(limit)
    model = Path(scene).resolve(strict=True)
    if rules is None:
        if report or lock or sources:
            raise ValueError('A contract is required for an audit')
        return inventory(model)
    if not report:
        raise ValueError('Specify a new report path when providing rules')
    if sources and not lock:
        raise ValueError('Supply --lock to check original sources')
    spec, output = Path(rules).resolve(strict=True), Path(report).resolve()
    if lock:
        from . import cycle
        sealed = cycle.read(Path(lock))
        originals = Path(sources).resolve(strict=True) if sources else None
        cycle.verify_lock(sealed,spec,originals)
    data = {}
    status = measure(model,spec,output,summary_out=data,limit=limit)
    if lock:
        cycle.verify_lock(sealed,spec,originals)
        if data.pop('measured_contract') != sealed['contract_sha256']:
            raise RuntimeError('Contract changed during measurement')
        data.update(contract_verified=True, sources_verified=originals is not None)
    else:
        data.pop('measured_contract')
    return dict(report=str(output),passed=status==0,**data)
