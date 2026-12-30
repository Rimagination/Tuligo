"""Only this path may package a graded model. Recompute the decision from source evidence."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED
import hashlib
import json

from .camera import read, basis
from .delivery import install
from .fitting import assess
from .intent import load
from .plan import prepare
from .quality import fingerprint
from .reconstruction import projection_nodes
from .requirements import GRADES, review_items
from .workflow import _detail_checks, _revision, decide, release_items


def _connected_views(views, nodes):
    """A front and a plan of unrelated parts do not establish their common scale."""
    groups=[]
    for view in views:
        current=set(projection_nodes(nodes, view.projection))
        for group in groups.copy():
            if current & group:
                current.update(group)
                groups.remove(group)
        groups.append(current)
    return len(groups)==1


def _ready(root, decision, status, analysis, views, contract, observations, brief, model):
    issues = list(decision['blockers'])
    bound = status.get('intent')
    if not bound:
        return ['Missing confirmed intent in the reconstruction plan']
    # The bound FILM plan adds source origins after interpreting the user's answers.
    if any(bound.get(k) != brief[k] for k in ('schema','request','choices','selected','basis','focus',
                                               'reconstruction_target','deliverables')):
        issues.append('The approved request and the revision intent differ')
    if bound.get('production')!=brief.get('production'):
        issues.append('Production scope differs from the reviewed request')
    if brief['questions'] or 'default' in brief['basis'].values():
        issues.append('Resolve all five user choices before delivery')
    if model and fingerprint(Path(model)) != status['scene_sha256']:
        issues.append('The proposed GLB differs from the reviewed model')
    level = brief['selected']['level']
    minimum = brief['reconstruction_target']
    if level in ('L4', 'L5', 'FILM'):
        minimum = 'final'
    if decision['stage'] not in GRADES or GRADES.index(decision['stage']) < GRADES.index(minimum):
        issues.append(f"{level} requires {minimum}, current stage is {decision['stage']}")
    if decision['review_required']:
        issues.append('Revision review is open')
    if level in ('L4', 'L5'):
        # Two small tilts of the same elevation do not establish its depth.
        directions=[basis(v.shot)[1][:,2] for v in views]
        if not any(abs(a @ b) <= 2**-.5 and analysis['views'][i]['image_sha256'] !=
                   analysis['views'][j]['image_sha256']
                   for i,a in enumerate(directions) for j,b in enumerate(directions[:i])):
            issues.append('An independent transverse or plan view is required to verify depth')
        for view in analysis['views']:
            if view.get('origin') != 'documented':
                issues.append('Document the independent source of '+view['id'])
        for name, spec in bound['features'].items():
            if not spec.get('rules') or not spec.get('regions'):
                issues.append('Missing geometric and local evidence for '+name)
    items = release_items(bound)
    if not isinstance(observations.get('requirements'), dict) or set(items)!=set(observations['requirements']):
        issues.append('Missing user requirement review for this revision')
    else:
        issues.extend(review_items(items, observations['requirements'], 'requirement'))
    qa, audit, scan = [read(root / f'{name}.json') for name in ('quality', 'measurements', 'scan')]
    if any(obj['scene_sha256'] != status['scene_sha256'] for obj in (qa, audit, scan)):
        issues.append('Model checks belong to a different GLB')
    if not qa['passed'] or not scan['complete']:
        issues.append('File validation or assembly scan is incomplete')
    if level in ('L4','L5') and not _connected_views(views, audit['coverage']['nodes']):
        issues.append('Independent part projections need a common reference verifying overall layout')
    if level=='L2' and len(audit['coverage']['nodes'])>1:
        if not any(r['kind'] in ('count','ring') for r in contract['rules']):
            issues.append('L2 needs a measured component count for a multi-part model')
        if any(n['scope']=='untested' for n in audit['coverage']['nodes'].values()):
            issues.append('Check all component identities and connections for L2')
    if minimum != 'calibrated':
        issues.extend(_detail_checks(analysis, audit, qa, scan))
    if minimum=='final' and (decision['visual_review_required'] or not status['rendered']):
        issues.append('Rendered review required')
    if brief['selected']['style'] in ('realistic','photo','cinema') and not status['rendered']:
        issues.append('The chosen presentation requires rendered views')
    for i, view in enumerate(views,1):
        sub = f'view-{i}'
        record = read(root/sub/'comparison.json')
        if status['rendered'] and any(observations['views'][view.name]['facets'][k]['status']!='pass'
                                      for k in ('materials','lighting')):
            issues.append('Materials or lighting still need review in '+view.name)
        if record['threshold_failed'] or record['clipped'] or record['iou'] < view.minimum:
            issues.append('Unresolved projection in '+view.name)
        if any(r['failed'] for r in record['regions']):
            issues.append('Unresolved local geometry in '+view.name)
        if record['appearance'] and record['appearance']['image_sha256'] != status['files'].get(sub+'/trace/rounds/frame1.png'):
            issues.append('Unbound render in '+view.name)
    if not issues:
        # Never trust an edited status file, a cached pass flag, or an old decision.json.
        fresh = assess(root/'model.glb', views, contract)
        issues.extend(fresh['failures'])
        if fresh != read(root/'history.json')['selected']:
            issues.append('Fresh geometry checks disagree with the reviewed measurements')
    return list(dict.fromkeys(issues))


def deliver(folder, notes, *, intent, output=None, check=False, model=None, production=None, review=None):
    """Publish only a new ZIP of the reviewed files, or return blockers without writing."""
    if bool(output) == bool(check):
        raise ValueError('Choose --check or --output FILE.zip')
    root = Path(folder).resolve(strict=True)
    brief = load(intent)
    if brief.get('next_question'):
        raise ValueError(brief['text'])
    observations = read(notes)
    from .routing import shot_based
    if shot_based(brief.get('production',{})):
        if production or review:
            raise ValueError('Use deliver BUILD REVIEWED --intent ORIGINAL for cinematic review')
        from .production import approval, _link
        build=_link(root)
        status=dict(scene_sha256=build['record']['files']['model.glb'])
        issues,extra,evidence=approval(root,notes,brief,status,{})
        if model and fingerprint(Path(model))!=status['scene_sha256']:
            issues.append('The proposed GLB differs from the reviewed model')
        result=dict(requested_level=brief['selected']['level'],approved_level=None,goal=brief['production']['goal'],
                    scope=brief['film']['scope'],revision_id=build['id'],**status,
                    stage='awaiting_review' if issues else 'reviewed',delivery_allowed=not issues,
                    review_required=bool(issues),blockers=issues,delivered=False)
        if issues or check:
            return result
        evidence.update(visual=build['record']['visual'],period=build['record']['plan'].get('period'))
        files={k:build['record']['files'][k] for k in ('model.glb','quality.json','inspection.json','scan.json')}
        def unchanged():
            return (_link(root)['id']==build['id'] and read(notes)==observations and load(intent)==brief
                    and (not model or fingerprint(Path(model))==status['scene_sha256']))
        return _publish(root,output,brief,result,{},files,root,extra,evidence,unchanged)
    decision, reviews, findings, status, analysis, views, contract = decide(root, observations)
    issues = _ready(root, decision, status, analysis, views, contract, observations, brief, model)
    extra={}
    evidence=None
    if brief['schema']==2:
        if not production or not review:
            issues.append('Supply --production and --review for this production request')
        elif not issues:
            from .production import approval
            blockers,extra,evidence=approval(production,review,brief,status,analysis)
            issues.extend(blockers)
    elif production or review:
        raise ValueError('Use a production intent for production delivery')
    result = dict(requested_level=brief['selected']['level'], approved_level=None,
                  stage=decision['stage'], revision_id=decision['revision_id'],
                  scene_sha256=status['scene_sha256'], delivery_allowed=not issues,
                  review_required=bool(issues), blockers=issues, delivered=False)
    if issues or check:
        return result
    files = {name:sha for name,sha in status['files'].items() if name in
             ('model.glb','analysis.json','contract.json','measurements.json','quality.json','scan.json')}
    for i in range(1,len(views)+1):
        sub = f'view-{i}/'
        regions = [f'region-{j+1}.png' for j in range(len(views[i-1].regions))]
        for name in ('comparison.json','comparison.png','shot.json',*regions):
            files[sub+name] = status['files'][sub+name]
        if status['rendered']:
            name = sub+'trace/rounds/frame1.png'
            files[name] = status['files'][name]
    for key,spec in analysis.get('photographs',{}).items():
        prefix=f'photos/{key}/'
        for name in ('rounds/frame1.png','receipt.json','shot.json','art.json'):
            files[prefix+name]=status['files'][prefix+name]
        if 'design' in spec:
            files[prefix+'design.png']=status['files'][prefix+'design.png']
    record = dict(decision, views=reviews, findings=findings, requirements=observations['requirements'])
    def unchanged():
        return (_revision(root)==status and brief==load(intent) and read(notes)==observations
                and prepare(status['plan'])[0].get('plan_id')==status['plan_id']
                and (not model or fingerprint(Path(model))==status['scene_sha256'])
                and (not evidence or approval(production,review,brief,status,analysis)==([],extra,evidence)))
    return _publish(root,output,brief,result,record,files,production,extra,evidence,unchanged)


def _publish(root,output,brief,result,record,files,production,extra,evidence,unchanged):
    path = Path(output).resolve()
    if path.suffix.lower() != '.zip' or path.exists():
        raise ValueError('Use a new .zip path')
    result.update(approved_level=result['requested_level'], delivered=True, package=str(path))
    if evidence:
        result.update(production_id=evidence['id'],approved_products=brief['production']['products'],
                      approved_quality=brief['production']['quality'])
        if 'model' not in result['approved_products']:
            files={}
    record.update(result)
    path.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=path.parent) as stage:
        archive = Path(stage)/'release.zip'
        with ZipFile(archive, 'x', ZIP_DEFLATED) as z:
            for name in files:
                z.write(root/name, name)
            if evidence:
                for name in extra:
                    z.write(Path(production)/name,name)
                z.writestr('production-review.json',json.dumps(evidence,ensure_ascii=False,indent=2))
            z.writestr('decision.json', json.dumps(record,ensure_ascii=False,indent=2))
            z.writestr('intent.json', json.dumps(brief,ensure_ascii=False,indent=2))
        with ZipFile(archive) as z:
            for name,sha in {**files,**extra}.items():
                with z.open(name) as f:
                    if hashlib.file_digest(f,'sha256').hexdigest()!=sha:
                        raise ValueError('Archive changed during assembly: '+name)
        if not unchanged():
            raise ValueError('Delivery inputs changed')
        install([(archive,path)])
    return result
