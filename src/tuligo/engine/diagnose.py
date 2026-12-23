"""Local measurements for repair, never a claim of visual or historical fidelity."""
from copy import deepcopy
from pathlib import Path
import re

import numpy as np
from PIL import Image

from .camera import read, save
from .glb import read_glb
from .guided import forbidden_crossings, support_gaps
from .iterate import finite, metadata
from .quality import fingerprint
from .reconstruction import load_reference


def _gray(image):
    with Image.open(image) as im:
        gray = np.asarray(im.convert('L'))
    h,w = gray.shape
    if h < 5 or w < 5:
        raise ValueError('Need at least 5 x 5 pixels for a noise estimate')
    return gray


def _tiles(gray):
    # Bound memory for larger images. The overlap supplies the outer neighbors.
    for y in range(0,gray.shape[0]-2,128):
        tile = gray[y:y+130].astype(np.float32)
        mid = tile[1:-1,1:-1]
        neighbors = [tile[1:-1,:-2],tile[1:-1,2:],tile[:-2,1:-1],tile[2:,1:-1]]
        lo,hi = np.minimum.reduce(neighbors),np.maximum.reduce(neighbors)
        flat = (hi-lo<=12) & (lo>5) & (hi<250)
        delta = mid - sum(neighbors)*.25
        yield mid,flat,delta


def frame_change(first, second):
    """Repeated outliers are a clue to stable specular/geometry detail, not an exemption."""
    left,right = _gray(first),_gray(second)
    if left.shape!=right.shape:
        raise ValueError('Expected identical dimensions for render comparisons')
    counts = np.zeros(256,dtype=np.int64)
    before = after = common = 0
    for (a,ma,da),(b,mb,db) in zip(_tiles(left),_tiles(right)):
        counts += np.bincount(np.abs(a-b).astype(np.uint8).ravel(),minlength=256)
        s,t = ma & (da>12), mb & (db>12)
        before += int(s.sum())
        after += int(t.sum())
        common += int((s & t).sum())
    return dict(previous_bright=before,current_bright=after,repeated_bright=common,
                repeated_fraction=common/before if before else None,
                difference_p95=int(np.searchsorted(counts.cumsum(),counts.sum()*.95)),
                scope='Same camera and exposure. Samples can be correlated. Repeated positions require visual review.')


def frame_metrics(image):
    """Residual against four neighbors on low-contrast patches, in 8-bit display levels."""
    gray = _gray(image)
    h,w = gray.shape
    residuals,total,spikes = [],0,0
    for _,flat,delta in _tiles(gray):
        total += int(flat.sum())
        spikes += int(((delta>12)&flat).sum())
        if flat.any():
            residuals.append(np.bincount(np.rint(abs(delta[flat])*4).astype(int),minlength=1021))
    usable = total >= max(16, int(w*h*.01))
    p95 = float(np.searchsorted(np.cumsum(np.sum(residuals,axis=0)),total*.95))/4 if usable else None
    return dict(width=w,height=h,smooth_pixels=total,residual_p95=p95,
                bright_fraction=spikes/total if usable else None,
                clipped=float(np.mean(gray>=252)),image_sha256=fingerprint(Path(image)),
                scope='Edge-limited spatial residual, includes texture. Not a pure noise estimate.')


def _swatch(views, spec):
    view = next((v for v in views if v.name == spec['view']),None)
    if not view or set(spec) != {'view','box_xyxy'}:
        raise ValueError('Specify a registered reference view and a color patch')
    info,photo,mask = load_reference(view.folder)
    x,y,r,b = spec['box_xyxy']
    if (not all(type(k) is int for k in (x,y,r,b)) or not 0<=x<r<=photo.width or not 0<=y<b<=photo.height
            or not mask[y:b,x:r].all() or (r-x)*(b-y)<9):
        raise ValueError('Sample at least nine reference foreground pixels')
    patch = np.asarray(photo.convert('RGB'))[y:b,x:r]
    rgb = np.median(patch.reshape(-1,3),axis=0)/255
    return np.where(rgb<=.04045,rgb/12.92,((rgb+.055)/1.055)**2.4).tolist(),info['image_sha256']


def material_plan(doc, art, controls, views=()):
    """Apply only sourced render overrides. GLB values, pixels and evidence stay untouched."""
    look = deepcopy(art)
    table = look.setdefault('materials',{})
    names = {m.get('name'):m for m in doc.get('materials',[]) if m.get('name')}
    aliases = look.get('aliases',{})
    changes,targets = [],set()
    for name,item in controls.items():
        if (name not in names or not isinstance(item,dict) or not isinstance(item.get('source'),str) or not item['source'].strip()
                or set(item)-{'source','target','swatch'}):
            raise ValueError('Identify a material and the source for its adjustment: '+name)
        key = aliases.get(name,name)
        if key in targets or sum(aliases.get(n,n)==key for n in names)>1:
            raise ValueError('Use independent bindings for adjusted materials: '+key)
        targets.add(key)
        target = dict(item.get('target',{}))
        evidence = None
        if 'swatch' in item:
            if 'color' in target:
                raise ValueError('Select one color source')
            target['color'],evidence = _swatch(views,item['swatch'])
        if not target or set(target)-{'color','roughness','metallic','transmission','ior','smooth_deg'}:
            raise ValueError('Invalid material controls for '+name)
        for field,value in target.items():
            values = value if field=='color' else [value]
            lo,hi = {'ior':(1.,4.),'smooth_deg':(.01,90.)}.get(field,(0.,1.))
            if (not isinstance(values,list) or len(values)!=(3 if field=='color' else 1)
                    or not all(finite(x) and lo<=x<=hi for x in values)):
                raise ValueError('Invalid material value for '+name+'/'+field)
        slot = table.setdefault(key,{})
        if any(slot.get(k)!=v for k,v in target.items()):
            changes.append(dict(name=name,binding=key,source=item['source'],image_sha256=evidence,
                                before=deepcopy(slot),target=target))
            slot.update(target)
    return look,changes


def scene_metrics(scene, profile, art, views=()):
    scene = Path(scene)
    sha = fingerprint(scene)
    doc = metadata(scene)
    _,changes = material_plan(doc,art,profile.get('materials',{}),views)
    nodes,_ = read_glb(scene)
    problems = []
    def finding(code,name,**values):
        problems.append(dict(code=code,name=name,**values))
    info = {n.get('name'):n['mesh'] for n in doc['nodes'] if 'mesh' in n}
    lookup = {k:art.get('aliases',{}).get(k,k) for k in
              (m.get('name') for m in doc.get('materials',[]))}
    used = set()
    def keys(name):
        parts = doc['meshes'][info[name]]['primitives']
        for p in parts:
            if 'material' in p:
                yield doc['materials'][p['material']].get('name')
    for name,(t,extras) in nodes.items():
        if name in info:
            used.update(keys(name))
        if extras.get('aec_state') in ('assumed','conflict'):
            finding('PROVENANCE',name,state=extras['aec_state'])
        if len(t)<12:
            finding('SPARSE_MESH',name,triangles=len(t))
    for m in doc.get('materials',[]):
        name = m.get('name')
        if name not in used:
            continue
        pbr = m.get('pbrMetallicRoughness',{})
        key = lookup[name]
        slot = art.get('materials',{}).get(key,{})
        if m.get('alphaMode','OPAQUE')!='OPAQUE' and not slot.get('transmission'):
            finding('UNMAPPED_ALPHA',name,mode=m['alphaMode'])
        if any(k in pbr for k in ('baseColorTexture','metallicRoughnessTexture')) or 'normalTexture' in m:
            if key not in art.get('pbr',{}):
                finding('UNMAPPED_TEXTURE',name)
        if slot.get('transmission') and slot.get('metallic',pbr.get('metallicFactor',0))>.05:
            finding('METALLIC_TRANSMISSION',name)
    for s in profile.get('detail',[]):
        if (not isinstance(s,dict) or not isinstance(s.get('pattern'),str) or not s['pattern'].strip()
                or type(s.get('curved',False)) is not bool
                or set(s)-{'pattern','min_triangles','curved','max_edge_m'} or
                type(s.get('min_triangles',1)) is not int or s.get('min_triangles',1)<1
                or 'max_edge_m' in s and (not finite(s['max_edge_m']) or s['max_edge_m']<=0)):
            raise ValueError('Invalid mesh detail check')
        group = [k for k in nodes if re.fullmatch(s['pattern'],k)]
        if not group:
            finding('MISSING_COMPONENT',s['pattern'])
        for name in group:
            t = nodes[name][0]
            if len(t)<s.get('min_triangles',1):
                finding('LOW_DETAIL',name,triangles=len(t),minimum=s['min_triangles'])
            if 'max_edge_m' in s:
                length = max(float(np.linalg.norm(t[:,i]-t[:,i-1],axis=1).max()) for i in range(3))
                if length>s['max_edge_m']:
                    finding('LONG_FACET',name,edge_m=length,limit=s['max_edge_m'])
            if s.get('curved') and name in info:
                flat = []
                for primitive in doc['meshes'][info[name]]['primitives']:
                    if 'material' not in primitive:
                        continue
                    n = doc['materials'][primitive['material']].get('name')
                    key = lookup[n]
                    embedded = art.get('pbr',{}).get(key,{}).get('asset') == 'glb:uv0'
                    extra = primitive.get('extras')
                    skin = isinstance(extra,dict) and extra.get('tuligo_smooth') is True
                    if (embedded or skin) and 'NORMAL' in primitive['attributes']:
                        continue
                    if not art.get('materials',{}).get(key,{}).get('smooth_deg'):
                        flat.append(n)
                if flat:
                    finding('FLAT_SHADING_RISK',name,materials=flat)
    for row in support_gaps(nodes,profile.get('supports',[])):
        if row['failed']:
            finding('UNSUPPORTED',row['part'],**row)
    for row in forbidden_crossings(doc,nodes,profile.get('avoid_crossings',[])):
        finding('FORBIDDEN_CROSSING',row['part'],**row)
    for change in changes:
        finding('MATERIAL_TARGET',change['name'],change=change)
    if fingerprint(scene)!=sha:
        raise ValueError('Scene changed during diagnosis')
    return dict(scene_sha256=sha,meshes=len(nodes),triangles=sum(len(t) for t,_ in nodes.values()),
                findings=problems,scope='Checks and risk indicators. Unspecified detail and material fidelity need visual review.')


def diagnose(scene, *, image=None, art=None, controls=None, plan=None, report=None):
    from .plan import prepare
    profile = read(controls) if controls else {}
    views = prepare(plan)[1] if plan else ()
    result = scene_metrics(scene,profile,read(art) if art else {},views)
    if image:
        result['frame'] = frame_metrics(image)
        result['findings'] += frame_issues(result['frame'],profile.get('render',{}))
    result.update(delivery_allowed=False,review_required=bool(result['findings']))
    if report:
        save(Path(report),result)
    return result


def frame_issues(metrics, policy):
    if metrics['residual_p95'] is None:
        return [dict(code='INSUFFICIENT_FLAT_PIXELS')]
    issues = []
    for key,default in [('residual_p95',3.),('bright_fraction',.001),('clipped',.012)]:
        limit = policy.get('max_'+key,default)
        if not finite(limit) or limit<0:
            raise ValueError('Invalid image limit: '+key)
        if metrics[key]>limit:
            issues.append(dict(code=key.upper(),value=metrics[key],limit=limit))
    return issues
