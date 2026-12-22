"""Heuristic scene diagnostics, separate from design constraints and format QA."""
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path
import re

import numpy as np
from .diagnostics import limit_size
from .glb import read_glb, hit
from .quality import fingerprint


def _signature(t):
    # Independent of face order, winding, signed zero and local coordinate systems.
    points = np.ascontiguousarray(t + 0.).view('V24').reshape(-1, 3)
    faces = np.sort(points, axis=1).view('V72').reshape(-1)
    return hashlib.sha256(np.sort(faces).tobytes()).digest()


def _pierce(a, b):
    """A proper edge crossing has points on both sides of the other triangle."""
    p, q, r = b.transpose(1, 0, 2)
    n = np.cross(q-p, r-p)
    n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1.e-30)
    distance = np.einsum('ijk,ik->ij', a-p[:,None], n)
    later = np.roll(distance, -1, axis=1)
    i, j = np.where((distance * later < 0) & (np.minimum(abs(distance), abs(later)) > 1.e-7))
    if not len(i):
        return False
    s = distance[i,j] / (distance[i,j] - later[i,j])
    x = a[i,j] + s[:,None]*(a[i,(j+1)%3]-a[i,j])
    side = np.cross(np.roll(b[i], -1, axis=1)-b[i], x[:,None]-b[i])
    return bool((np.einsum('ijk,ik->ij', side, n[i]) > 1.e-12).all(axis=1).any())


def _crossing(a, b, budget):
    # Split the larger triangle set, discarding subtrees outside the common box.
    stack = [(a, b)]
    while stack:
        if budget[0] <= 0:
            return None
        a, b = stack.pop()
        budget[0] -= len(a) + len(b)
        low = np.maximum(a.min((0,1)), b.min((0,1)))
        high = np.minimum(a.max((0,1)), b.max((0,1)))
        if (high < low).any():
            continue
        def clip(t):
            return t[((t.max(1)>=low) & (t.min(1)<=high)).all(1)]
        a, b = clip(a), clip(b)
        if not len(a) or not len(b):
            continue
        if len(a)*len(b) > 2048:
            if len(b)>len(a):
                a, b = b, a
            centers = a.mean(1)
            axis = np.ptp(centers, axis=0).argmax()
            left, right = np.array_split(centers[:,axis].argsort(), 2)
            stack.extend(((a[left], b), (a[right], b)))
        else:
            i,j = np.where(((a.min(1)[:,None] <= b.max(1)) &
                            (a.max(1)[:,None] >= b.min(1))).all(2))
            budget[0] -= len(i)
            if len(i) and (_pierce(a[i], b[j]) or _pierce(b[j], a[i])):
                return True
    return False


def _enveloped(t, p, span):
    # A hint for aligned or nested solids. Never proof that an open shell is solid.
    direction = np.array([.617,.983,.391])*span
    return all(hit(t, p, p+d)[0] is not None for d in (direction,-direction))


def _rings(groups, bounds):
    for stem, names in groups.items():
        if len(names)<5:
            continue
        centers = np.array([(bounds[n][0]+bounds[n][1])*.5 for n in names])
        xy = centers[:,:2]-centers[:,:2].mean(0)
        a = np.column_stack((xy*2, np.ones(len(names))))
        sol, _, rank, _ = np.linalg.lstsq(a, (xy*xy).sum(1), rcond=None)
        if rank<3:
            continue
        xy = xy-sol[:2]
        radii = np.linalg.norm(xy,axis=1)
        radius = np.median(radii)
        if radius<=1.e-7 or np.ptp(centers[:,2])>radius*.02 or np.max(abs(radii-radius))>radius*.02:
            continue
        angles = np.arctan2(xy[:,1], xy[:,0])
        order = angles.argsort()
        gaps = np.diff(np.r_[angles[order],angles[order[0]]+2*np.pi])
        median = np.median(gaps)
        if median<=0 or gaps.max()>np.pi:
            continue
        deviations = np.where(abs(gaps-median)>median*.25)[0]
        if len(deviations):
            yield dict(code='RING_SPACING', group=stem, median_arc_m=float(median*radius),
                       gaps=[dict(after=names[order[i]], arc_m=float(gaps[i]*radius)) for i in deviations])


def scan(scene, *, report=None, max_edge=None, ground=None, limit=8, budget=5000000):
    limit_size(limit)
    if max_edge is not None and not (math.isfinite(max_edge) and max_edge>0):
        raise ValueError('max-edge must be positive metres')
    if ground is not None and not math.isfinite(ground):
        raise ValueError('Expected finite ground level')
    if type(budget) is not int or budget<1:
        raise ValueError('Supply a positive pair work budget')
    path = Path(scene)
    digest = fingerprint(path)
    labels = {}
    def label(buf, i, pi, part, matrix, faces, triangles):
        labels[f'node_{i}'] = buf.doc['nodes'][i].get('name') or f'node_{i}'
    indexed,_ = read_glb(path, indexed=True, primitive=label)
    names = Counter(labels.values())
    nodes = {}
    for key,item in indexed.items():
        name = labels[key]
        if names[name]>1:
            name = f'{name} [{key}]'
        while name in nodes:
            name += f' [{key}]'
        nodes[name] = item
    bounds, seen, groups = {}, {}, defaultdict(list)
    findings = []
    for name, (t, _) in nodes.items():
        bounds[name] = t.min((0,1)), t.max((0,1))
        sig = _signature(t)
        if sig in seen:
            findings.append(dict(code='DUPLICATE', nodes=[seen[sig],name]))
        seen.setdefault(sig,name)
        edges = np.linalg.norm(t-np.roll(t,1,axis=1),axis=2)
        lengths = edges.max(axis=1)
        lengths = lengths[lengths>0]
        if len(lengths):
            threshold = max_edge if max_edge is not None else 30*float(np.median(lengths))
            if edges.max()>threshold:
                findings.append(dict(code='LONG_EDGE', node=name, longest_m=float(edges.max()),
                                     threshold_m=threshold, basis='explicit' if max_edge else '30x median triangle span'))
        m = re.fullmatch(r'(.+?\D)\d+',name)
        if m:
            groups[m[1]].append(name)
    findings.extend(_rings(groups,bounds))
    floor = min(low[2] for low,_ in bounds.values()) if ground is None else ground
    graph = defaultdict(set)
    connected = set()
    active = []
    work = [budget]
    truncated = False
    # Sweep along X. Bounds touching is conservative for possible support.
    for n in sorted(nodes,key=lambda k: bounds[k][0][0]):
        lo,hi = bounds[n]
        if lo[2]<=floor+1.e-5:
            connected.add(n)
        active = [k for k in active if bounds[k][1][0]>=lo[0]-1.e-5]
        for k in active:
            work[0] -= 1
            if work[0] <= 0:
                truncated = True
                break
            low,high = np.maximum(lo,bounds[k][0]),np.minimum(hi,bounds[k][1])
            if (high-low < -1.e-5).any():
                continue
            graph[k].add(n)
            graph[n].add(k)
            if (high-low <= 1.e-6).any():
                continue
            a,b = nodes[k][0],nodes[n][0]
            if a.shape==b.shape and np.array_equal(a,b):
                continue
            mid = (high+low)*.5
            span = 3*max(np.linalg.norm(hi-lo),np.linalg.norm(bounds[k][1]-bounds[k][0]))
            work[0] -= len(a)+len(b)
            if work[0]<=0:
                truncated=True
                break
            if _enveloped(a,mid,span) and _enveloped(b,mid,span):
                findings.append(dict(code='POSSIBLE_OVERLAP',nodes=[k,n],point_m=mid.tolist()))
            else:
                crossed = _crossing(a,b,work)
                if crossed is None:
                    truncated=True
                    break
                if crossed:
                    findings.append(dict(code='CROSSING',nodes=[k,n]))
        if truncated:
            break
        active.append(n)
    if truncated:
        findings.append(dict(code='INCOMPLETE', hint='Pair budget exhausted. Increase --budget or inspect subsets. Support not checked.'))
    else:
        todo=list(connected)
        while todo:
            extra=graph[todo.pop()]-connected
            connected.update(extra)
            todo.extend(extra)
        for n in sorted(set(nodes)-connected):
            findings.append(dict(code='FLOATING', node=n, bottom_m=float(bounds[n][0][2])))
    if fingerprint(path)!=digest:
        raise RuntimeError('Scene changed during scan')
    counts = Counter(f['code'] for f in findings)
    data=dict(scene_sha256=digest, scene_objects=len(nodes), floor_m=float(floor), counts=dict(counts),
              complete=not truncated, review_required=bool(findings),
              scope='Heuristics across named meshes. Possible support by bounds, approximate solid overlap, '
                    'XY rings of numbered nodes, no self-intersection proof. Intentional joints and gaps require review.')
    if report:
        out=Path(report)
        out.parent.mkdir(parents=True,exist_ok=True)
        with out.open('x',encoding='utf8') as file:
            json.dump(dict(**data,issues=findings),file,ensure_ascii=False,indent=2,allow_nan=False)
    # Include a sample of each category before filling remaining slots.
    findings.sort(key=lambda f: -f.get('longest_m',0)/f.get('threshold_m',1))
    first = {}
    for i,f in enumerate(findings):
        first.setdefault(f['code'],i)
    sample = list(first.values())
    selected = set(sample)
    sample.extend(i for i in range(len(findings)) if i not in selected)
    return dict(**data,issues=[findings[i] for i in sample[:limit]], omitted=max(0,len(findings)-limit),
                report=str(report) if report else None)
