"""Evidence-bound reconstruction revisions. Plain modeling and rendering remain independent."""
from pathlib import Path
import shutil

from .camera import read, save
from .diagnostics import inspect
from .fitting import assess, fit
from .intent import DETAIL, OPTIONS, PRESENTATION
from .plan import prepare
from .quality import fingerprint, validate
from .reconstruction import _digest, compare, review
from .requirements import GRADES, goal, review_items
from .scan import scan


def release_items(intent):
    selected=intent['selected']
    return [DETAIL[selected['level']], '观看方式 · '+OPTIONS['view'][selected['view']],
            PRESENTATION[selected['style']], *['交付项 · '+name for name in intent['deliverables']]]


def _revision(folder):
    root=Path(folder).resolve(strict=True)
    status=read(root/'status.json')
    required={'analysis.json','contract.json','model.glb','history.json','measurements.json','scan.json','quality.json'}
    if not required.issubset(status['files']) or status['files']['model.glb']!=status['scene_sha256']:
        raise ValueError('Incomplete or inconsistent revision manifest')
    for name,digest in status['files'].items():
        file=(root/name).resolve(strict=True)
        if not file.is_relative_to(root) or fingerprint(file)!=digest:
            raise ValueError('Revision evidence changed: '+name)
    return status


def _grade(status, pending, visual, goal):
    blockers=list(status['geometry_blockers'])
    stage='draft'
    if not blockers:
        stage='calibrated'
        if goal!='calibrated':
            blockers.extend(status['detail_blockers'])
            blockers.extend(pending)
        if not status['detail_blockers'] and not pending:
            stage='detailed'
    if goal=='final' and status['rendered']:
        blockers.extend(visual)
        if not blockers:
            stage='final'
    elif goal=='final' and not blockers:
        blockers.append('Generate rendered comparisons for every view')
    return dict(stage=stage,target=goal,review_required=bool(blockers),
                visual_review_required=stage!='final',blockers=blockers,delivery_allowed=False)


def _detail_checks(analysis, audit, qa, findings):
    reasons=[]
    if not analysis['multiple_directions']:
        reasons.append('Provide different reference images from at least two distinct directions')
    if not qa['passed']:
        reasons.append('Resolve independent format and mesh diagnostics in quality.json')
    if not findings['complete']:
        reasons.append('Complete the assembly scan with a larger --budget')
    # A group's occupied section cannot establish dimensions of every member.
    for name,item in audit['coverage']['nodes'].items():
        if not set(item['kinds'])-{'metadata','count','ports','grid'}:
            reasons.append('Measure individual geometry for '+name)
        if item['state'] in ('assumed','conflict'):
            reasons.append('Resolve '+item['state']+' provenance for '+name)
    return reasons


def _review_items(scan_data, qa, diagnostic=None):
    items={f'scan-{i}':issue for i,issue in enumerate(scan_data['issues'],1)}
    opened=qa['geometry'].get('stats',{}).get('open_or_nonmanifold',0)
    if opened:
        items['shells']=dict(code='OPEN_OR_NONMANIFOLD',count=opened)
    if qa['format'].get('warnings'):
        items['format']=dict(code='FORMAT_WARNINGS',count=qa['format']['warnings'])
    if diagnostic:
        for i,issue in enumerate(diagnostic['after']['findings'],1):
            if issue['code']!='PROVENANCE':
                items[f'diagnostic-{i}']=issue
        for name,frame in diagnostic['renders'].items():
            for i,issue in enumerate(frame['issues'],1):
                items[f'frame-{name}-{i}']=dict(issue,view=name)
    return {k:dict(finding=v,status='pending',note='') for k,v in items.items()}


def reconstruct(plan, folder=None, *, check=False, scene=None, recipe=None, previous=None,
                rounds=8, target=None, render=False, preset='studio', spp=32,
                budget=5000000, art=None, no_floor=False, improvement=None):
    if type(rounds) is not int or rounds<0:
        raise ValueError('Supply a valid target and a nonnegative number of rounds')
    if check and (scene or recipe or folder or previous or render):
        raise ValueError('Use --check with the plan only')
    analysis,views,contract,adjust=prepare(plan)
    intent=analysis.get('intent')
    target=goal(intent,target)
    analysis['target']=target
    if (check or intent) and target!='calibrated' and not analysis['multiple_directions']:
        analysis['blockers'].append('Supply independent images from two directions for '+target)
        analysis.update(stage='blocked',review_required=True)
    if check or analysis['review_required']:
        analysis['delivery_allowed']=False
        return analysis
    if not folder or bool(scene)==bool(recipe):
        raise ValueError('Supply a new revision folder and either --scene or --recipe')
    before=_revision(previous) if previous else None
    if before and before['plan_id']!=analysis['plan_id']:
        raise ValueError('Evidence, measurements, parameters or cameras changed. Start a new series.')
    out=Path(folder).resolve()
    out.mkdir(parents=True,exist_ok=False)
    save(out/'analysis.json',analysis)
    save(out/'contract.json',contract)
    path=out/'model.glb'
    diagnostic = None
    policy = None
    if improvement is not None:
        from .diagnose import material_plan, scene_metrics
        from .guided import fit_scene
        from .iterate import metadata
        from .improve import validate as validate_profile
        policy=validate_profile(improvement,spp)
        original=Path(scene).resolve(strict=True)
        base=read(art) if art else {}
        before_metrics=scene_metrics(original,improvement,base,views)
        art,changes=material_plan(metadata(original),base,improvement.get('materials',{}),views)
        history=fit_scene(original,path,improvement.get('geometry',[]),rounds,views,contract,
                          improvement.get('supports',[]),improvement.get('avoid_crossings',[]))
        if history['input_sha256']!=before_metrics['scene_sha256']:
            raise ValueError('Source changed after diagnostics')
        after=scene_metrics(path,improvement,art,views)
        diagnostic=dict(before=before_metrics,after=after,profile=improvement,materials=changes,
                        art=art,renders={},delivery_allowed=False)
    elif recipe:
        starting=read(recipe)
        save(out/'initial.json',starting)
        selected,history=fit(starting,adjust,rounds,views,contract,out)
        save(out/'recipe.json',selected)
    else:
        original=Path(scene).resolve(strict=True)
        shutil.copyfile(original,path)
        if fingerprint(original)!=fingerprint(path):
            raise ValueError('Input changed during copy')
        metrics=assess(path,views,contract)
        history=dict(selected=metrics,moves=[],trials=[],stop='external_geometry')
    save(out/'history.json',history)
    digest=fingerprint(path)
    measured=inspect(path,out/'contract.json',out/'measurements.json')
    audit=read(out/'measurements.json')
    qa=validate(path,report=out/'quality.json')
    scan(path,budget=budget,report=out/'scan.json')
    findings=read(out/'scan.json')
    if any(doc['scene_sha256']!=digest for doc in (qa,findings,audit)):
        raise ValueError('Geometry changed during inspection')
    geometry=list(history['selected']['failures'])
    if not measured['passed'] and not geometry:
        raise ValueError('Measured constraints disagree with the selected geometry')
    details=_detail_checks(analysis,audit,qa,findings)
    if diagnostic:
        if diagnostic['after']['scene_sha256']!=digest or history['scene_sha256']!=digest:
            raise ValueError('Changed geometry after repair')
        for problem in diagnostic['after']['findings']:
            if problem['code'] in ('MISSING_COMPONENT','LOW_DETAIL','LONG_FACET','UNSUPPORTED','MATERIAL_TARGET','FORBIDDEN_CROSSING'):
                details.append(problem['code']+'/'+problem['name'])
    # Only request a final image after the numeric requirements hold.
    # Explicit --render also permits diagnostics of a failing draft.
    rendered=render or (target=='final' and not geometry and not details)
    reviews={}
    results=[]
    files=['analysis.json','contract.json','model.glb','history.json','measurements.json',
           'quality.json','scan.json']
    if recipe:
        files.extend(['initial.json','initial.glb','recipe.json'])
    for i,view in enumerate(views,1):
        sub=f'view-{i}'
        root=out/sub
        result=compare(path,view.folder,root,shot=view.shot,regions=view.regions,
                       min_iou=view.minimum,previous=Path(previous)/sub if previous else None,
                       render=rendered,preset=preset,spp=spp,art=art,no_floor=no_floor,projection=view.projection,
                       feedback_policy=policy)
        record=read(root/'comparison.json')
        if (record['scene_sha256']!=digest or record['reference_id']!=analysis['views'][i-1]['reference_id']
                or record['iou']!=history['selected']['views'][view.name]['iou']):
            raise ValueError('Geometry, projection or reference changed during comparison')
        if (record['threshold_failed'] or record['clipped']) and not geometry:
            raise ValueError('Comparison disagrees with the selected geometry')
        files.extend(f'{sub}/{name}' for name in ('comparison.json','comparison.png','shot.json',
                                                  'difference.png','silhouette.png'))
        files.extend(f"{sub}/{row['board']}" for row in result['regions'])
        if rendered:
            files.extend([f'{sub}/trace/rounds/frame1.png',f'{sub}/trace/art.json'])
            if diagnostic:
                selection=read(root/'trace/selection.json')
                chosen=selection['trials'][selection['selected']-1]
                if (selection['scene_sha256']!=digest or chosen['frame']['image_sha256']!=record['appearance']['image_sha256']
                        or chosen['art_sha256']!=fingerprint(root/'trace/art.json')):
                    raise ValueError('Render feedback evidence changed')
                diagnostic['renders'][view.name]=selection
                files.append(f'{sub}/trace/selection.json')
        reviews[view.name]=read(root/'notes.json')
        start=history.get('initial',{}).get('views',{}).get(view.name)
        results.append(dict(id=view.name,folder=sub,iou=result['iou'],iou_delta=result['iou_delta'],
                            initial_iou=start['iou'] if start else None,minimum=view.minimum,
                            failed_regions=[r for r in result['regions'] if r['failed']]))
    photos=analysis.get('photographs',{})
    if rendered and photos:
        from .camera import trace
        from .diagnose import frame_metrics, frame_issues
        for key,spec in photos.items():
            prefix=f'photos/{key}/'
            dest=out/prefix
            look=read(art) if art else {}
            if spec['neutral']:
                look={k:look[k] for k in ('pbr','materials','ray_scale','aliases','node_materials','surface_overrides') if k in look}
            result=trace(path,dest,width=spec['width'],spp=spp,shot=spec['shot'],preset='studio' if spec['neutral'] else preset,
                         art=look,no_floor=no_floor,adaptive=spp>=16)
            image=dest/'rounds/frame1.png'
            if result['scene_sha256']!=digest or fingerprint(image)!=result['image_sha256']:
                raise ValueError('Changed photograph or model: '+key)
            metrics=frame_metrics(image)
            save(dest/'receipt.json',dict(scene_sha256=digest,spec=spec,frame=metrics,
                                          issues=frame_issues(metrics,policy or {}),warnings=result['warnings'],
                                          sampling=result.get('sampling'),art_sha256=fingerprint(dest/'art.json')))
            files.extend(prefix+n for n in ('rounds/frame1.png','receipt.json','shot.json','art.json'))
            if 'design' in spec:
                shutil.copyfile(Path(analysis['plan']).parent/spec['design'],dest/'design.png')
                files.append(prefix+'design.png')
    if diagnostic:
        save(out/'diagnosis.json',diagnostic)
        files.append('diagnosis.json')
    pending=_review_items(findings,qa,diagnostic)
    if fingerprint(path)!=digest or prepare(plan)[0].get('plan_id')!=analysis['plan_id']:
        raise ValueError('Model or evidence changed during reconstruction')
    status=dict(plan=analysis['plan'],plan_id=analysis['plan_id'],scene_sha256=digest,
                rendered=rendered,folder=str(out),views=results,geometry_blockers=geometry,
                detail_blockers=details,findings=list(pending),moves=len(history['moves']),
                stop=history['stop'],previous=before['scene_sha256'] if before else None,
                measurement_issues=measured.get('issues',[]),
                limits=analysis['analysis']['limits'])
    notes=dict(views=reviews,findings=pending)
    tasks=['Review '+k for k in pending]
    if photos:
        notes['photographs']={k:dict(status='pending',note='') for k in photos}
        tasks.extend('Review photograph '+k for k in photos)
    if intent:
        status['intent']=intent
        notes['requirements']={k:dict(status='pending',note='') for k in release_items(intent)}
        notes['features']={key:dict(status='pending',note='') for key in intent['features']}
        tasks.extend(review_items(intent['features'],notes['features'],'feature'))
        if 'film' in intent:
            checks=intent['film']['review']
            notes['film']={key:dict(status='pending',note='') for key in checks}
            tasks.extend(review_items(checks,notes['film'],'film check'))
    status.update(_grade(status,tasks,
                         ['Review each comparison and complete observations.json'],target))
    status['files']={name:fingerprint(out/name) for name in files}
    save(out/'status.json',status)
    save(out/'observations.json',dict(revision_id=_digest(status),**notes))
    return {k:v for k,v in status.items() if k!='files'}


def decide(folder, notes, *, target=None):
    """Evaluate the current files. Never use a saved decision as authorization."""
    root=Path(folder).resolve()
    status=_revision(root)
    intent=status.get('intent')
    if intent and target in GRADES and GRADES.index(target)<GRADES.index(status['target']):
        raise ValueError('Keep the selected revision target.')
    if intent and target is None and status['target']!='calibrated':
        target=status['target']
    target=goal(intent,target,accepting=True)
    observations=read(notes)
    if observations['revision_id']!=_digest(status):
        raise ValueError('Review belongs to a different revision')
    analysis,views,contract,_=prepare(status['plan'])
    if (analysis.get('plan_id')!=status['plan_id'] or analysis.get('intent')!=intent
            or read(root/'contract.json')!=contract):
        raise ValueError('Original evidence or plan changed. Recheck against current evidence.')
    findings=observations['findings']
    if set(findings)!=set(status['findings']) or set(observations['views'])!={v['id'] for v in status['views']}:
        raise ValueError('Review all views and findings in this revision')
    diagnostic=read(root/'diagnosis.json') if 'diagnosis.json' in status['files'] else None
    original=_review_items(read(root/'scan.json'),read(root/'quality.json'),diagnostic)
    pending=[]
    for key,item in findings.items():
        if item['finding']!=original[key]['finding']:
            raise ValueError('Review finding changed')
        if item['status'] not in ('pending','pass','revise'):
            raise ValueError('Use pending, pass or revise')
        if item['status']!='pass' or not item['note'].strip():
            pending.append(f"Review {key}: {item['note']}")
    visual=[]
    reviews={}
    rejected=[]
    if len(views)!=len(status['views']) or set(original)!=set(findings):
        raise ValueError('Revision evidence is incomplete')
    for i,view in enumerate(status['views']):
        key=view['id']
        sub=view['folder']
        if sub!=f'view-{i+1}' or key!=views[i].name:
            raise ValueError('Revision view order changed')
        data=read(root/sub/'comparison.json')
        if (data['scene_sha256']!=status['scene_sha256'] or data['reference_id']!=analysis['views'][i]['reference_id']
                or data['min_iou']!=views[i].minimum or data['region_rules']!=views[i].regions
                or data.get('projection')!=views[i].projection
                or data['shot']!=views[i].shot or bool(data['appearance'])!=status['rendered']):
            raise ValueError('View does not match the reviewed model and plan: '+key)
        decision=review(root/view['folder'],observations['views'][key])
        reviews[key]=decision
        visual.extend(f"{key}/{item['facet']}: {item['note']}" for item in decision['actions'])
        for facet,item in decision['facets'].items():
            if item['status']=='revise':
                rejected.append((facet,f"{key}/{facet}: {item['note']}"))
    if intent:
        pending.extend(review_items(intent['features'],observations.get('features'),'feature'))
        if 'film' in intent:
            pending.extend(review_items(intent['film']['review'],observations.get('film'),'film check'))
        for key,decision in reviews.items():
            for facet in ('shape','structure','detail'):
                if decision['facets'][facet]['status']=='pending':
                    pending.append(f'Review {key}/{facet}')
    photos=analysis.get('photographs',{})
    if photos:
        pending.extend(review_items(photos,observations.get('photographs'),'photograph'))
        if not status['rendered']:
            pending.append('Render the requested photographs')
        else:
            for key,spec in photos.items():
                prefix=f'photos/{key}/'
                hashes=status['files']
                receipt=read(root/prefix/'receipt.json')
                shot=read(root/prefix/'shot.json')
                shot.pop('context',None)
                if (receipt['spec']!=spec or receipt['scene_sha256']!=status['scene_sha256']
                        or shot!=spec['shot'] or receipt['frame']['width']!=spec['width']
                        or any(prefix+n not in hashes for n in ('shot.json','receipt.json'))
                        or receipt['art_sha256']!=hashes.get(prefix+'art.json')
                        or receipt['frame']['image_sha256']!=hashes.get(prefix+'rounds/frame1.png')
                        or spec.get('design_sha256')!=hashes.get(prefix+'design.png')):
                    raise ValueError('Photograph evidence changed: '+key)
                if receipt['issues']:
                    pending.append('Resolve image quality issues in photograph '+key)
    outcome=_grade(status,pending,visual,target)
    if photos:
        outcome['photographs']=observations['photographs']
    if intent and target=='calibrated':
        # A lower production target still requires closing findings and user priorities.
        outcome['blockers'].extend(x for x in pending if x not in outcome['blockers'])
        outcome['review_required']=bool(outcome['blockers'])
    if intent:
        outcome.update(intent=intent,features=observations['features'])
        if 'film' in intent:
            outcome['film']=observations['film']
        if any(v['status']=='revise' for group in ('features','film') for v in outcome.get(group,{}).values()):
            outcome['stage']='draft'
            outcome['review_required']=True
            if target=='calibrated':
                outcome['blockers'].append('Revise rejected features')
    for facet,reason in rejected:
        if facet in ('shape','structure'):
            outcome['stage']='draft'
        elif facet=='detail' and outcome['stage']=='detailed':
            outcome['stage']='calibrated'
        if reason not in outcome['blockers']:
            outcome['blockers'].append(reason)
        outcome['review_required']=True
    outcome.update(revision_id=observations['revision_id'],scene_sha256=status['scene_sha256'],
                   limits=status['limits'],
                   scope='Declared views and measurements plus recorded local review. Unseen surfaces remain uncertain.')
    if intent and 'film' in intent:
        outcome['scope']=intent['film']['scope']
    return outcome,reviews,findings,status,analysis,views,contract


def accept(folder, notes, report, *, target=None):
    """Record a review. The separate delivery check binds it to the user's selections."""
    outcome,reviews,findings,*_=decide(folder,notes,target=target)
    outcome['report']=str(Path(report).resolve())
    save(Path(report),dict(**outcome,views=reviews,findings=findings))
    return outcome
