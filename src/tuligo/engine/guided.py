"""Bounded static GLB fitting. All trials use the original image masks and cameras."""
from copy import deepcopy
import json
import re
import shutil
import struct

import numpy as np

from .fitting import _improves, assess, score
from .glb import hit, read_glb
from .iterate import binary_digest, finite, metadata, verify_export
from .quality import fingerprint
from .reconstruction import project, projection_nodes


def _controls(specs, doc, nodes, views):
    active = {doc['nodes'][i].get('name'): doc['nodes'][i]
              for i in doc['scenes'][doc.get('scene', 0)]['nodes']}
    shown = {v.name: projection_nodes(nodes, v.projection).keys() for v in views}
    assigned, names, groups = set(), set(), []
    for s in specs:
        required = {'id','pattern','view','source','axis','op','min','max','step'}
        if (not isinstance(s, dict) or set(s) - {'pivot'} != required or
                not all(isinstance(s[k], str) and s[k].strip() for k in ('id','pattern','source','view'))
                or s['id'] in names or s['axis'] not in ('x','y','z') or s['op'] not in ('scale','shift')):
            raise ValueError('Use a unique, sourced adjustment on one axis of a named assembly')
        names.add(s['id'])
        scale = s['op'] == 'scale'
        if (not all(finite(s[k]) for k in ('min','max','step')) or s['min'] >= s['max']
                or not s['min'] <= int(scale) <= s['max'] or s['step'] <= 0
                or (scale and (s['min'] <= 0 or not finite(s.get('pivot'))))
                or (not scale and 'pivot' in s)):
            raise ValueError('Invalid range, pivot or step for '+s['id'])
        selected = [name for name in nodes if re.fullmatch(s['pattern'], name)]
        if not set(selected).intersection(shown.get(s['view'], ())):
            raise ValueError('Adjustment has no visible component in its reference: '+s['id'])
        for name in selected:
            node = active.get(name)
            key = (name,s['axis'],s['op'])
            if (key in assigned or not node or node.get('children') or 'matrix' in node
                    or node.get('rotation',[0,0,0,1]) != [0,0,0,1] or 'skin' in node
                    or len([n for n in doc['nodes'] if n.get('name') == name]) != 1):
                raise ValueError('Use independent unrotated root meshes with unique controls: '+name)
            assigned.add(key)
        groups.append(selected)
    return groups


def _edits(specs, groups, values, ports):
    changes = {}
    for spec, group, value in zip(specs, groups, values):
        scale = spec['op'] == 'scale'
        if value == int(scale):
            continue
        axis = 'xyz'.index(spec['axis'])
        for name in group:
            item = changes.setdefault(name,dict(scale=[1.,1.,1.],offset_m=[0.,0.,0.]))
            if scale:
                item['scale'][axis] = value
                item['offset_m'][axis] += float((1-value)*(spec['pivot']-ports[name][axis]))
            else:
                item['offset_m'][axis] += value
    return changes


def _export(src, dest, doc, changes):
    """Only rewrite the scene header. Check every byte of the original mesh buffer."""
    if not changes:
        shutil.copyfile(src, dest)
        return
    new = deepcopy(doc)
    for node in new['nodes']:
        edit = changes.get(node.get('name'))
        if edit:
            x,y,z = edit['scale']
            node['scale'] = [v*s for v,s in zip(node.get('scale',[1.]*3),(x,z,y))]
            x,y,z = edit['offset_m']
            node['translation'] = [v+s for v,s in zip(node.get('translation',[0.]*3),(x,z,-y))]
    data = json.dumps(new,ensure_ascii=False,allow_nan=False,separators=(',',':')).encode()
    data += b' '*(-len(data)%4)
    with src.open('rb') as inp, dest.open('xb') as out:
        _,_,size,n,chunk = struct.unpack('<4sIIII',inp.read(20))
        out.write(struct.pack('<4sIIII',b'glTF',2,size+len(data)-n,len(data),chunk))
        out.write(data)
        inp.seek(n,1)
        shutil.copyfileobj(inp,out)
    verify_export(doc,binary_digest(src),changes,dest)


class _Masks:
    """Project each unchanged assembly once. No approximate rendering or mesh decimation."""
    def __init__(self, nodes, views, groups):
        self.slices = {}
        moving = set().union(*groups)
        for v in views:
            parts = projection_nodes(nodes,v.projection)
            sets = {}
            for name in parts:
                key = tuple(i for i,g in enumerate(groups) if name in moving and name in g)
                sets.setdefault(key,[]).append(name)
            self.slices[v.name] = [(key,names,{}) for key,names in sets.items()]

    def draw(self, v, nodes, values):
        result = np.zeros_like(v.mask)
        clipped = False
        for indices,names,cache in self.slices[v.name]:
            key = tuple(values[i] for i in indices)
            if key not in cache:
                if len(cache) >= 3:
                    cache.pop(next(iter(cache)))
                cache[key] = project({k:nodes[k] for k in names},v.shot,v.mask.shape[::-1])
            mask,clip = cache[key]
            result |= mask
            clipped |= clip
        return result,clipped


def support_gaps(nodes, pairs):
    """Positive gaps are physical separation. Optional XY stations test local support."""
    rows = []
    for pair in pairs:
        upper, lower = pair['part'],pair['base']
        tolerance = pair['max_gap_m']
        if (upper == lower or not finite(tolerance) or tolerance < 0 or
                set(pair)-{'part','base','max_gap_m','points_xy'}):
            raise ValueError('Invalid support pair')
        a,b = nodes[upper][0],nodes[lower][0]
        points = pair.get('points_xy',[None])
        if not isinstance(points,list) or not points:
            raise ValueError('Specify nonempty support stations')
        for xy in points:
            gap = float(a[:,:,2].min()-b[:,:,2].max())
            if xy is not None:
                if not isinstance(xy,list) or len(xy)!=2 or not all(map(finite,xy)):
                    raise ValueError('Invalid support station')
                low = [*xy,min(a[:,:,2].min(),b[:,:,2].min())-1]
                high = [*xy,max(a[:,:,2].max(),b[:,:,2].max())+1]
                foot = hit(a,low,high)[0]
                surface = hit(b,high,low)[0]
                gap = None if foot is None or surface is None else float(foot[2]-surface[2])
            rows.append(dict(part=upper,base=lower,xy=xy,gap_m=gap,
                             failed=gap is None or gap>tolerance))
    return rows


def forbidden_crossings(doc, nodes, checks):
    """Test named solids against the requested material batches of a second mesh.

    A water surface can share a node with its masonry. Retain primitive order
    when slicing transformed triangles and never exempt the node from scan().
    """
    from .scan import _crossing
    resources = {n.get('name'):n for n in doc['nodes'] if 'mesh' in n}
    issues = []
    for item in checks:
        if (not isinstance(item,dict) or set(item)!={'part_pattern','obstacle','materials','source'}
                or not all(isinstance(item[k],str) and item[k].strip()
                           for k in ('part_pattern','obstacle','source'))
                or not isinstance(item['materials'],list) or not item['materials']
                or not all(isinstance(k,str) and k.strip() for k in item['materials'])):
            raise ValueError('Specify the parts, obstacle mesh, solid materials and source')
        name = item['obstacle']
        parts = [k for k in nodes if re.fullmatch(item['part_pattern'],k)]
        if name not in nodes or name not in resources or not parts or name in parts:
            raise ValueError('Check the part and obstacle bindings: '+name)
        mesh = doc['meshes'][resources[name]['mesh']]
        triangles = nodes[name][0]
        batches,found,offset = [],set(),0
        for p in mesh['primitives']:
            idx = p['indices'] if 'indices' in p else p['attributes']['POSITION']
            size = doc['accessors'][idx]['count']//3
            key = doc['materials'][p['material']].get('name') if 'material' in p else None
            if key in item['materials']:
                batches.append(triangles[offset:offset+size])
                found.add(key)
            offset += size
        if found!=set(item['materials']) or offset!=len(triangles):
            raise ValueError('Missing or inconsistent solid materials: '+name)
        obstacle = np.concatenate(batches)
        work = [100000000]
        for part in parts:
            hit = _crossing(nodes[part][0],obstacle,work)
            if hit is None or work[0]<=0:
                raise ValueError('Incomplete crossing test: '+part+'/'+name)
            if hit:
                issues.append(dict(part=part,obstacle=name,materials=sorted(found)))
    return issues


def fit_scene(src, dest, specs, rounds, views, contract, supports=(), avoid_crossings=()):
    if type(rounds) is not int or not 0 <= rounds <= 100 or not isinstance(specs,list):
        raise ValueError('Expected a geometry list and 0..100 sweeps')
    digest = fingerprint(src)
    doc = metadata(src)
    nodes,ports = read_glb(src)
    groups = _controls(specs,doc,nodes,views)
    masks = _Masks(nodes,views,groups)
    values = [float(s['op']=='scale') for s in specs]
    steps = [s['step'] for s in specs]

    def trial():
        changed,locations = nodes.copy(),ports.copy()
        for name,edit in _edits(specs,groups,values,ports).items():
            tris,meta = nodes[name]
            locations[name] = ports[name]+edit['offset_m']
            changed[name] = ((tris-ports[name])*edit['scale']+locations[name],meta)
        for row in support_gaps(changed,supports):
            if row['failed']:
                raise ValueError('Missing support: '+str(row))
        collisions = forbidden_crossings(doc,changed,avoid_crossings)
        if collisions:
            raise ValueError('Forbidden crossing: '+str(collisions[0]))
        return score(changed,locations,contract,views,lambda v: masks.draw(v,changed,values))

    best = initial = trial()
    moves,trials = [],[]
    stalls = 0
    stop = 'round_limit' if specs else 'no_adjustable_fields'
    for sweep in range(1,rounds+1):
        if not best['failures'] or not specs:
            break
        previous = list(values)
        for i,s in enumerate(specs):
            start = selected = values[i]
            for shift in (-steps[i],steps[i]):
                x = min(s['max'],max(s['min'],start+shift))
                if x == start:
                    continue
                values[i] = x
                entry = dict(sweep=sweep,id=s['id'],before=start,value=x)
                trials.append(entry)
                try:
                    candidate = trial()
                except ValueError as exc:
                    entry['rejected'] = str(exc)
                    continue
                entry.update(loss=candidate['loss'],failures=candidate['failures'],
                             iou={k:v['iou'] for k,v in candidate['views'].items()})
                if _improves(candidate,best):
                    best,selected = candidate,x
            values[i] = selected
            if selected != start:
                moves.append(dict(sweep=sweep,id=s['id'],before=start,after=selected,
                                  loss=best['loss'],failures=best['failures']))
            if not best['failures']:
                break
        if previous == values:
            stalls += 1
            if stalls >= 2:
                stop = 'stalled'
                break
            steps = [step/2 for step in steps]
        else:
            stalls = 0
    if not best['failures']:
        stop = 'within_tolerances'
    changes = _edits(specs,groups,values,ports)
    _export(src,dest,doc,changes)
    del masks,nodes,ports
    if fingerprint(src) != digest or assess(dest,views,contract) != best:
        raise ValueError('Original or exported scene disagrees with reference fit')
    if supports or avoid_crossings:
        exported = read_glb(dest)[0]
        if (any(r['failed'] for r in support_gaps(exported,supports)) or
                forbidden_crossings(metadata(dest),exported,avoid_crossings)):
            raise ValueError('Support or crossing constraint failed after export')
    return dict(input_sha256=digest,scene_sha256=fingerprint(dest),initial=initial,
                selected=best,controls=specs,changes=changes,moves=moves,trials=trials,stop=stop)
