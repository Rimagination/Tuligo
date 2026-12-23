"""Rebuild intersecting parametric skins as one exterior triangle shell."""
from dataclasses import dataclass
import json
import subprocess

import numpy as np

from .forge import executable
from .glb import read_glb
from .organic import _vector, verify, required_links
from .quality import orientation


@dataclass
class Net:
    xyz: np.ndarray
    labels: np.ndarray
    faces: np.ndarray


def _build(spec, sources):
    if set(spec)-{'parts','radius_m','cell_m','joints','ground_m','tint'}:
        raise ValueError("Unknown fusion setting")
    names = spec['parts']
    joints = spec.get('joints', {})
    if set(joints)-set(names[1:]):
        raise ValueError("Set joint radii on the added skins only")
    cell = float(spec['cell_m'])
    radius = float(spec['radius_m'])
    if not 0 < cell < np.inf or not 0 <= radius < np.inf:
        raise ValueError("Invalid cell size or blend radius")
    header = dict(cell_m=cell,parts=[])
    fields = []
    for i,name in enumerate(names):
        t = sources[name][0]
        rule = joints.get(name,{})
        if set(rule) not in (set(), {'radius_m'}, {'radius_m','center_m','reach_m'}):
            raise ValueError("Expected radius_m and an optional centre and reach")
        settings = dict(faces=len(t),radius_m=rule.get('radius_m',radius if i else 0))
        if 'center_m' in rule:
            settings.update(center_m=_vector(rule['center_m']).tolist(),reach_m=rule['reach_m'],
                            base_m=min(float(rule['radius_m']),radius))
        header['parts'].append(settings)
        fields.append(t.astype('<f4').tobytes())
    payload = (json.dumps(header,allow_nan=False)+'\n').encode()+b''.join(fields)
    program,env = executable()
    job = subprocess.run([program,'--fuse-skin'],env=env,input=payload,
                         capture_output=True,timeout=180)
    if job.returncode:
        raise ValueError("Skin fusion failed: "+job.stderr.decode('utf8','replace')[-500:])
    n,m = map(int,np.frombuffer(job.stdout,'<u4',2))
    if len(job.stdout) != 8+16*n+12*m:
        raise ValueError("Invalid native fusion result")
    xyz = np.frombuffer(job.stdout,'<f4',3*n,8).reshape(n,3).copy()
    labels = np.frombuffer(job.stdout,'<u4',n,8+12*n)
    faces = np.frombuffer(job.stdout,'<u4',3*m,8+16*n).reshape(m,3)
    if not np.isfinite(xyz).all() or faces.max()>=n or labels.max()>=len(names):
        raise ValueError("Invalid fusion geometry")
    if 'ground_m' in spec:
        ground = float(spec['ground_m'])
        if not np.isfinite(ground) or abs(xyz[:,2].min()-ground)>cell:
            raise ValueError("Ground correction exceeds one cell")
        # Seat each contacting foot without moving facial attachment anchors.
        z = xyz[:,2]
        for i in range(len(names)):
            region = labels==i
            if region.any() and abs(z[region].min()-ground)<=cell:
                bottom = z[region].min()
                z[region] += (ground-bottom)*np.clip(1-(z[region]-bottom)/(3*cell),0,1)
        z[:] = np.maximum(z,ground)
    return Net(xyz,labels,faces)


def prepare(doc,skins,mesh):
    spec = doc['fusion']
    names = spec['parts']
    if (not isinstance(names,list) or not 2<=len(names)<=128 or len(set(names))!=len(names)
            or set(names)-skins.keys()):
        raise ValueError("Fuse two or more distinct organic skins")
    if any(set(join['parts']) & set(names) for join in doc.get('soft_joins',[])):
        raise ValueError("Remove soft_joins on fused parts")
    sources = {name:(skins[name].triangles(),{}) for name in names}
    verify(sources,[(a,b) for a,b in required_links(doc) if a in sources and b in sources])
    net = _build(spec,sources)
    root = names[0]
    mesh.info[root]['tuligo_sources'] = names
    mesh.info[root]['tuligo_cell_m'] = spec['cell_m']
    for name in names[1:]:
        del mesh.parts[name]
    return {root:net}


def _topology(faces, count, owner, names):
    # Pair directed half-edges by their shared vertex IDs. For every outgoing
    # half-edge, twin then next rotates once around its source vertex.
    edges = faces[:,[0,1,1,2,2,0]].reshape(-1,2).astype(np.int64)
    a,b = edges.T
    keys = np.minimum(a,b)*count+np.maximum(a,b)
    order = np.argsort(keys).reshape(-1,2)
    left,right = order.T
    if ((keys[left]!=keys[right]).any() or (keys[left[1:]]==keys[left[:-1]]).any()
            or (a[left]!=b[right]).any()):
        raise ValueError("Unwelded or inconsistently oriented fusion edges")
    twin = np.empty(len(edges),dtype=np.int32)
    twin[order] = order[:,::-1]
    nxt = twin//3*3+(twin+1)%3
    ids = np.arange(len(edges),dtype=np.int32)
    root = ids.copy()
    for _ in range(len(edges).bit_length()):
        least = np.minimum(root,root[nxt])
        if np.array_equal(root,least):
            break
        root,nxt = least,nxt[nxt]
    if np.count_nonzero(root==ids)!=count or not np.bincount(a,minlength=count).all():
        raise ValueError("Multiple surface fans at a vertex. Adjust fusion resolution or radius.")
    pairs = owner[order//3]
    different = pairs[pairs[:,0]!=pairs[:,1]]
    links,frequencies = np.unique(np.sort(different,axis=1),axis=0,return_counts=True)
    joins = [[names[i],names[j],int(n)] for (i,j),n in zip(links,frequencies)]
    return dict(edges=len(order),nonmanifold_vertices=0,shared_edges=joins)


def contacts(nodes, links, report):
    adjacent = {frozenset((a,b)) for a,b,_ in report['shared_edges']}
    rest = []
    for a,b in links:
        if a in report['parts'] and b in report['parts']:
            if frozenset((a,b)) not in adjacent:
                raise ValueError(f"No shared fusion edge for {a} and {b}")
        else:
            rest.append((a,b))
    verify(nodes,rest)
    return [list(pair) for pair in links]


def regions(path, spec, *, audit=False):
    """Recover anatomical regions from shared, indexed triangles for visibility tests."""
    names = spec['parts']
    root = names[0]
    groups, report = {}, {}
    def inspect(buf,i,pi,primitive,m,faces,tri):
        node = buf.doc['nodes'][i]
        if node.get('name')!=root:
            return
        if node['extras']['tuligo_sources']!=names:
            raise ValueError("Inconsistent fusion labels")
        attr = primitive['attributes']['_TULIGO_PART']
        ids = buf.array(attr).ravel().astype(int)
        a,b,c = ids[faces].T
        owner = np.where(b==c,b,a)
        for k,name in enumerate(names):
            group = tri[owner==k]
            if not len(group):
                raise ValueError(f"No visible surface for {name}. Check blend or cell size.")
            groups[name] = (group,{})
        if audit:
            shell = orientation(tri)
            if shell != dict(closed=1,open_or_nonmanifold=0,inconsistent=0,inward=0):
                raise ValueError(f"Expected one closed, outward fused skin. Check overlap or cell size. {shell}")
            report.update(root=root,parts=names,vertices=len(ids),triangles=len(tri),
                          cell_m=spec['cell_m'],**shell,**_topology(faces,len(ids),owner,names))
    nodes,_ = read_glb(path,primitive=inspect)
    if not groups:
        raise ValueError("Missing fused skin")
    nodes.update(groups)
    return nodes,report
