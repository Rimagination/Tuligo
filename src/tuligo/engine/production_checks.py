"""Production source register, unit conversion and independent GLB measurements."""
from pathlib import Path
import hashlib
import math
import re
import numpy as np

from .authoring import positive
from .glb import read_glb
from .quality import fingerprint
from .routing import shot_based

UNITS={'mm':.001,'cm':.01,'m':1.,'in':.0254,'ft':.3048,'relative':None}
DOCUMENTS={'documented','survey','drawing','sketch','concept','generated','design','inferred'}
BRANCH_PROOF={'survey':{'survey'},'replica':{'documented','drawing','survey'},
              'history':{'documented','survey'},'sketch':{'sketch'},'concept':{'concept','generated','sketch','documented'}}


def text(v):
    return isinstance(v,str) and bool(v.strip())


def table(value, description):
    if not isinstance(value,dict) or any(not re.fullmatch(r'[\w.-]{1,100}',k) or not isinstance(v,dict)
                                         for k,v in value.items()):
        raise ValueError('Use stable named records for '+description)
    return value


def inputs(doc, base, brief):
    """Take an independent snapshot. Sources are never derived from exported geometry."""
    spec=brief['production']
    branch=spec['branch']
    level=brief['selected']['level']
    exact=spec['route']=='precision'
    cinematic=shot_based(spec)
    sources=table(doc.get('sources',{}),'sources')
    origins=set()
    refs={}
    blockers=[]
    if exact and not text(doc.get('datum')):
        blockers.append('Specify the coordinate, elevation and unit basis')
    for key,s in sources.items():
        origin=s.get('origin')
        if origin not in DOCUMENTS or not text(s.get('note')):
            raise ValueError('Missing origin, version or basis for '+key)
        if origin in ('inferred','design') and not s.get('file'):
            pass
        else:
            p=(base/s['file']).resolve(strict=True)
            if not p.is_file() or not p.stat().st_size:
                raise ValueError('Empty source '+key)
            refs[key]=dict(path=str(p),sha256=fingerprint(p))
        if origin=='inferred' and s.get('critical',not cinematic):
            blockers.append('Unresolved critical inference: '+key)
        if s.get('conflict'):
            blockers.append('Source conflict: '+key)
        if (spec['reference_policy']=='no_images' and (origin in ('concept','generated','sketch') or
                (key in refs and Path(refs[key]['path']).suffix.lower() in ('.jpg','.jpeg','.png','.webp','.tif','.bmp')))):
            raise ValueError('This task excludes reference images')
        if (spec['reference_policy']=='documented' or level in ('L4','L5')) and origin in ('concept','generated','sketch'):
            raise ValueError('Design images cannot prove documentary requirements')
        origins.add(origin)
    if not cinematic and branch in BRANCH_PROOF and not origins & BRANCH_PROOF[branch]:
        blockers.append('Missing source for '+branch)
    if cinematic and not sources:
        blockers.append('Describe the reference basis and inferred design in sources')
    if branch=='history' and not text(doc.get('period')):
        blockers.append('Identify target period')
    if branch=='engineering' and not origins & {'design','drawing','documented','survey'}:
        blockers.append('Identify approved drawing or design input')
    if not cinematic and level=='FILM' and spec['reference_policy']=='no_images':
        blockers.append('FILM needs independent design views. No images authorized.')
    if not cinematic and (branch=='concept' or level=='FILM'):
        if len({r['sha256'] for k,r in refs.items() if sources[k]['origin'] in
                ('concept','generated','sketch','documented','drawing')})<2:
            blockers.append('Provide distinct views of one design')
    params=table(doc.get('parameters',{}),'parameters')
    values={}
    for key,s in params.items():
        unit=s.get('unit')
        if unit not in UNITS or s.get('source') not in sources or not positive(s.get('value')):
            raise ValueError('Expected positive value, unit and registered source for '+key)
        scale=UNITS[unit]
        if scale is None:
            if exact or not positive(doc.get('design_scale_m')):
                raise ValueError('Relative proportions require a creative design_scale_m')
            scale=doc['design_scale_m']
        values[key]=s['value']*scale
        if not positive(values[key]):
            raise ValueError('Nonfinite dimension '+key)
    rules=table(doc.get('checks',{}),'checks')
    if cinematic:
        linked={r['target'] for r in rules.values() if isinstance(r.get('target'),str)}
        for key in sorted((set(spec['locked']) & params.keys()) - linked):
            blockers.append('Connect locked dimension to an independent check: '+key)
    if exact and not rules:
        blockers.append('Declare independently sourced measurements')
    dimensions={}
    for key,s in rules.items():
        origin=sources.get(s.get('source'),{}).get('origin')
        if not origin or not positive(s.get('tolerance')):
            raise ValueError('Provide a tolerance and source for '+key)
        if (exact or cinematic) and origin in ('generated','concept','sketch','inferred'):
            blockers.append('Unconfirmed measurement source: '+key)
        if level in ('L4','L5') and origin not in ({'survey'} if level=='L5' else {'documented','drawing','survey'}):
            blockers.append('Unsubstantiated measurement: '+key)
        kinds=set(s)&{'gap','span','count','min','max','product','distance'}
        if len(kinds)!=1:
            raise ValueError('Choose one measurement type for '+key)
        kind=kinds.pop()
        names=s[kind]
        if not isinstance(names,list) or not names or not all(map(text,names)) or len(set(names))!=len(names):
            raise ValueError('Use a list of distinct inputs for '+key)
        if kind in ('gap','distance') and len(names)!=2:
            raise ValueError('Two nodes required for '+key)
        if kind=='product':
            if set(names)-dimensions.keys():
                raise ValueError('Place dependent dimensions before '+key)
            dim=sum(dimensions[n] for n in names)
        elif kind=='count':
            dim=0
        else:
            dim=1
            if kind!='distance' and s.get('axis') not in ('x','y','z'):
                raise ValueError('Choose x, y or z for '+key)
        dimensions[key]=dim
        if 'target' in s:
            if dim!=1 or 'expected' in s or s['target'] not in values:
                raise ValueError('Invalid parameter link for '+key)
            if (level in ('L4','L5') or cinematic) and sources[params[s['target']]['source']]['origin']!=origin:
                blockers.append('Parameter provenance: '+key)
        elif type(s.get('expected')) not in (float,int) or not math.isfinite(s['expected']):
            raise ValueError('Specify independent expected value for '+key)
    return dict(values_m=values,files=refs,blockers=blockers)


def measure(scene, rules, values, *, surfaces=None):
    slots=set()
    def material(buffer, index, primitive, part, transform, faces, triangles):
        if 'material' in part:
            slots.add(buffer.doc['materials'][part['material']].get('name'))
    nodes,_=read_glb(scene,primitive=material if surfaces else None)
    missing_slots=set(surfaces or {})-slots
    if missing_slots:
        raise ValueError('Unbound GLB material slots: '+', '.join(sorted(missing_slots)))
    bounds={k:np.stack((m.min((0,1)),m.max((0,1)))) for k,(m,_) in nodes.items()}
    results={}
    for key,s in rules.items():
        kind=next(k for k in ('gap','span','min','max','count','product','distance') if k in s)
        names=s[kind]
        target=values[s['target']] if 'target' in s else s['expected']
        if kind=='product':
            parts=[results[n] for n in names]
            missing=sorted({item for r in parts for item in r['missing']})
            dim=sum(x['dimension'] for x in parts)
            measured=math.prod(r['actual'] for r in parts) if not missing else None
            depends=sorted({n for r in parts for n in r['nodes']})
        else:
            dim=0 if kind=='count' else 1
            missing=sorted(set(names)-bounds.keys())
            depends=names
            measured=None
            if not missing:
                boxes=np.stack([bounds[n] for n in names])
                if kind=='count':
                    measured=len(names)
                elif kind=='distance':
                    measured=float(np.linalg.norm(boxes[1].mean(0)-boxes[0].mean(0)))
                else:
                    lo,hi=boxes[:,:,'xyz'.index(s['axis'])].T
                    measured=float({'gap':lambda:lo[1]-hi[0],'span':lambda:hi.max()-lo.min(),
                                    'min':lambda:lo.min(),'max':lambda:hi.max()}[kind]())
        deviation=None if missing else measured-target
        results[key]=dict(actual=measured,expected=target,deviation=deviation,dimension=dim,
                          unit='count' if not dim else 'm' if dim==1 else 'm^'+str(dim),
                          tolerance=s['tolerance'],source=s['source'],nodes=depends,missing=missing,
                          passed=not missing and abs(deviation)<=s['tolerance'])
    return dict(results=results,objects={k:v.tolist() for k,v in bounds.items()},
                geometry={k:hashlib.sha256(np.ascontiguousarray(m)).hexdigest() for k,(m,_) in nodes.items()},
                failed=[k for k,v in results.items() if not v['passed']])
