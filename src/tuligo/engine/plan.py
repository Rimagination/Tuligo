"""Candidate-independent evidence and measurements for a reconstruction."""
from dataclasses import dataclass
from pathlib import Path
import re

import numpy as np

from .camera import basis, camera, read
from .examples import RULES
from .reconstruction import _digest, _profile, load_reference
from .regions import describe_regions
from .requirements import bind


@dataclass
class View:
    name: str
    folder: Path
    shot: dict
    mask: np.ndarray
    minimum: float
    regions: list
    projection: dict | None = None


def example():
    return dict(
        analysis=dict(proportions='Square face, equal depth from dimension sheet A',
                      assembly='One continuous solid panel without apertures',
                      profiles='Flat top and straight side edges',
                      scale_basis='1 m face on sheet A', limits='Back face unseen'),
        views=[dict(id='front', reference='front-ref', mask_review='Face isolated, no cast shadow',
                    camera_basis='Front survey axis, lens and distance on sheet A', min_iou=.98,
                    regions=[dict(id='top',box_xyxy=[60,35,140,70],edge='top',max_error_px=1),
                             dict(id='face',box_xyxy=[55,55,145,145],max_mismatch_px=0)])],
        contract=dict(metres_per_unit=1,coverage=[dict(pattern='Panel',require=['size','grid'])],
                      rules=[dict(id='dimensions',kind='size',mesh='Panel',xyz_m=[1,1,1],
                                  tol_m=.001,source='sheet A'),
                             dict(id='skin',kind='grid',pattern='Panel',origin_m=[-.48,-1,.02],
                                  u_m=[.96,0,0],v_m=[0,0,.96],depth_m=[0,2,0],
                                  cells=[10,10],expected=True,source='sheet A front')]),
        adjust=[dict(part='Panel',path=['params','size',0],min=.4,max=1.6,step=.1)])


def _text(value):
    return isinstance(value,str) and bool(value.strip())


def _contract(data):
    if data.get('metres_per_unit') != 1 or not data.get('coverage'):
        raise ValueError('Declare metres_per_unit 1 and coverage for the expected components')
    rules=data['rules']
    if not rules or len({r['id'] for r in rules}) != len(rules):
        raise ValueError('Declare unique measurement rules')
    kinds=set()
    for rule in rules:
        kind=rule['kind']
        if kind not in RULES or not _text(rule['id']) or not _text(rule.get('source')):
            raise ValueError('Supply a valid rule, id and evidence source for each measurement')
        if 'pattern' in rule:
            re.compile(rule['pattern'])
        kinds.add(kind)
    if not kinds.intersection({'size','level','position','radial','ring','row','gap','bevel'}):
        raise ValueError('Declare dimensional measurements from an independent source')
    if not kinds.intersection({'grid','ray','intersect','void','gap','row','ring','coplanar','prism','surface'}):
        raise ValueError('Declare structural checks for occupied regions, openings or relationships')
    for item in data['coverage']:
        if (not _text(item['pattern']) or not isinstance(item['require'],list)
                or set(item['require'])-RULES.keys()
                or not set(item['require'])-{'count','metadata','ports'}):
            raise ValueError('Require geometric coverage for each critical component pattern')
        re.compile(item['pattern'])


def prepare(plan):
    """Resolve paths relative to the plan. No access to a candidate in this phase."""
    file=Path(plan).resolve(strict=True)
    data=read(file)
    root=file.parent
    reasons=[]
    analysis=data.get('analysis',{})
    for key in ('proportions','assembly','profiles','scale_basis','limits'):
        if not _text(analysis.get(key)):
            reasons.append('Document analysis.'+key)
    contract=data.get('contract',{})
    errors=(OSError, KeyError, ValueError, TypeError, IndexError, re.error)
    try:
        if isinstance(contract,str):
            contract=read(root/contract)
        _contract(contract)
    except errors as exc:
        reasons.append(f'Check measurement contract: {exc}')
    views=[]
    details=[]
    if not data.get('views'):
        reasons.append('Supply at least one independent reference view')
    for i,item in enumerate(data.get('views',[]),1):
        try:
            name=item['id']
            if not _text(name) or any(v.name==name for v in views):
                raise ValueError('Use a unique view id')
            folder=(root/item['reference']).resolve()
            info,photo,mask=load_reference(folder)
            if not all(_text(item.get(k)) for k in ('mask_review','camera_basis')):
                raise ValueError('Record mask_review and camera_basis')
            if not _text(info.get('source')):
                raise ValueError('Identify the source of the reference')
            if type(item['min_iou']) not in (int,float) or not 0 < item['min_iou'] <= 1 or not item.get('regions'):
                raise ValueError('Set a positive silhouette threshold and critical regions')
            fixed=info.get('shot')
            if item.get('shot'):
                fixed=read(root/item['shot'])
            if not fixed:
                raise ValueError('Provide a fixed camera in reference or view.shot')
            w,h=photo.size
            shot=camera(None,h/w,shot=fixed)
            if abs(shot['height_ratio']*w-h)>.51:
                raise ValueError('Camera aspect differs from reference')
            local=describe_regions(mask,item['regions'])
            profile=_profile(mask)
            details.append(dict(id=name,reference_id=_digest(info),image_sha256=info['image_sha256'],
                                source=info['source'],shot=shot,box_xyxy=profile['box_xyxy'],
                                aspect=profile['aspect'],width_turns=profile['width_turns'],regions=local))
            if 'origin' in info:
                details[-1]['origin']=info['origin']
            projection=item.get('projection')
            if projection is not None:
                if (not isinstance(projection,dict) or set(projection)!={'include','basis'}
                        or not all(_text(v) for v in projection.values())):
                    raise ValueError('Document projection.include and independent projection.basis')
                re.compile(projection['include'])
                details[-1]['projection']=projection
            views.append(View(name,folder,shot,mask,item['min_iou'],item['regions'],projection))
        except errors as exc:
            reasons.append(f'Check view {i}: {exc}')
    # Counting a copied photo, or translating the same camera along its axis,
    # cannot supply a second direction of observation.
    multi=any(a['image_sha256']!=b['image_sha256'] and
              not np.allclose(basis(a['shot'])[1][:,2],basis(b['shot'])[1][:,2])
              for i,a in enumerate(details) for b in details[:i])
    result=dict(plan=str(file),stage='blocked' if reasons else 'planned',review_required=bool(reasons),
                blockers=reasons,analysis=analysis,views=details,multiple_directions=multi)
    evidence=[data,contract,details]
    # Additional photographs can be cropped. They never satisfy a measured view,
    # a region requirement or the minimum number of viewing directions.
    if 'photographs' in data:
        try:
            from .quality import fingerprint
            photos={}
            for p in data['photographs']:
                key=p['id']
                if (not re.fullmatch(r'[a-z][a-z0-9_-]{0,47}',key) or key in photos
                        or type(p['width']) is not int or not 64<=p['width']<=8192
                        or not _text(p['purpose']) or type(p.get('neutral',False)) is not bool):
                    raise ValueError('Specify a unique photograph id, width and purpose')
                item=dict(width=p['width'],purpose=p['purpose'],neutral=p.get('neutral',False),
                          shot=camera(None,shot=read(root/p['shot'])))
                if 'design' in p:
                    src=(root/p['design']).resolve(strict=True)
                    if not src.is_relative_to(root) or src.suffix.lower()!='.png' or not _text(p.get('source')):
                        raise ValueError('Supply a local PNG and its design source')
                    from PIL import Image
                    with Image.open(src) as image:
                        if image.format!='PNG':
                            raise ValueError('Expected a PNG design')
                        image.verify()
                    item.update(design=p['design'],source=p['source'],design_sha256=fingerprint(src))
                photos[key]=item
            if not photos or not data.get('intent'):
                raise ValueError('Photographs need confirmed intent and at least one camera')
            result['photographs']=photos
            evidence.append(photos)
        except errors as exc:
            reasons.append(f'Check photographs: {exc}')
            result.update(stage='blocked',review_required=True)
    if 'intent' in data:
        try:
            result['intent']=bind(root,data,contract,details)
            evidence.append(result['intent'])
        except errors as exc:
            reasons.append(f'Check intent: {exc}')
            result.update(stage='blocked',review_required=True)
    elif 'features' in data or 'survey' in data:
        reasons.append('Include intent to verify the requested features or survey')
        result.update(stage='blocked',review_required=True)
    if not reasons:
        result['plan_id']=_digest(evidence)
    return result,views,contract,data.get('adjust',[])
