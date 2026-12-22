"""Local render feedback and independent re-evaluation. No user choices or review answers are generated."""
from copy import deepcopy
from pathlib import Path
import shutil
from time import perf_counter

from .camera import PRESETS, read, save, trace
from .diagnose import frame_change, frame_issues, frame_metrics
from .iterate import finite
from .quality import fingerprint


def validate(profile, spp):
    if not isinstance(profile,dict) or set(profile)-{'geometry','supports','avoid_crossings','materials','detail','render'}:
        raise ValueError('Unexpected repair profile field. See tuligo guide improve')
    for field,kind in [('materials',dict),('detail',list),('geometry',list),('supports',list),('avoid_crossings',list)]:
        if field in profile and not isinstance(profile[field],kind):
            raise ValueError('Invalid '+field+' controls')
    policy = profile.get('render',{})
    if (not isinstance(policy,dict) or set(policy)-{'attempts','min_spp','start_spp','relative_error',
            'supersample','max_residual_p95','max_bright_fraction','max_clipped'}):
        raise ValueError('Unexpected render policy fields')
    start = policy.get('start_spp',min(128,spp))
    minimum = policy.get('min_spp',max(16,start//4))
    count = policy.get('attempts',3)
    error = policy.get('relative_error',.04)
    factor = policy.get('supersample',1)
    if (not all(type(v) is int for v in (minimum,start,spp,count,factor)) or not 16<=minimum<=start<=spp<=4096
            or not 1<=count<=8 or factor not in (1,2) or not finite(error) or not 1e-6<=error<=1):
        raise ValueError('Use 16 <= min_spp <= start_spp <= spp <= 4096, 1..8 attempts, 1x or 2x and positive error <= 1')
    for k,v in policy.items():
        if k.startswith('max_') and (not finite(v) or v<0 or k!='max_residual_p95' and v>1):
            raise ValueError('Invalid image limit: '+k)
    return dict(attempts=count,start_spp=start,min_spp=minimum,relative_error=error,supersample=factor,**{
        k:v for k,v in policy.items() if k.startswith('max_')})


def _loss(issues):
    return (any(x['code']=='INSUFFICIENT_FLAT_PIXELS' for x in issues),len(issues),
            sum(x['value']/max(x['limit'],1e-8) for x in issues if 'value' in x))


def feedback(scene, folder, *, policy, width, spp, shot=None, preset='studio', art=None,
             no_floor=False, **camera):
    """Keep all immutable trials, publish only selected render evidence under trace/."""
    started = perf_counter()
    policy = validate({'render':policy},spp)
    root = Path(folder).resolve()
    src = Path(scene).resolve(strict=True)
    digest = fingerprint(src)
    look = {**PRESETS[preset], **deepcopy(read(art) if art else {})}
    # A saved supersampled look can be reused for a differently sized close-up.
    look.pop('output_width',None)
    if shot:
        shot = read(shot)
    root.mkdir(parents=True,exist_ok=False)
    trials = []
    best = None
    last_image = None
    count = policy['start_spp']
    tolerance = policy['relative_error']
    minimum = policy['min_spp']
    stop = 'attempt_limit'
    for i in range(1,policy['attempts']+1):
        path = root/'attempts'/str(i)
        look['adaptive'] = dict(min_spp=minimum,relative_error=tolerance)
        result = trace(src,path,width=width,spp=count,shot=shot,preset=preset,art=look,
                       supersample=policy['supersample'],no_floor=no_floor,**camera)
        if result['scene_sha256']!=digest or i>1 and read(path/'shot.json')!=read(root/'attempts/1/shot.json'):
            raise ValueError('Scene or camera changed between attempts')
        frame = frame_metrics(result['image'])
        if frame['image_sha256']!=result['image_sha256'] or frame['width']!=width:
            raise ValueError('Unexpected render evidence')
        issues = frame_issues(frame,policy)
        sampling = result['sampling']
        timing = read(Path(result['image']).with_suffix('.json'))
        trial = dict(attempt=i,frame=frame,issues=issues,spp=count,min_spp=minimum,relative_error=tolerance,
                     mean_spp=sampling['mean_spp'],samples=sampling['samples'],to_png_s=timing['to_png_s'],
                     art_sha256=fingerprint(path/'art.json'),exposure=look['exposure'])
        if last_image and trials[-1]['exposure']==trial['exposure']:
            if fingerprint(last_image)!=trials[-1]['frame']['image_sha256']:
                raise ValueError('A previous render was changed')
            trial['change'] = frame_change(last_image,result['image'])
        last_image = Path(result['image'])
        trials.append(trial)
        loss = _loss(issues)
        if best is None or loss<best[0]:
            best = loss,trial,result
        if not issues:
            stop = 'within_image_limits'
            break
        if i>=policy['attempts']:
            break
        if i>=3 and best[1]['attempt']<=i-2:
            stop = 'stalled'
            break
        codes = {x['code'] for x in issues}
        if 'INSUFFICIENT_FLAT_PIXELS' in codes:
            stop = 'insufficient_evidence'
            break
        # Limit exposure changes to highlight clipping. Never blur a failure away.
        if 'CLIPPED' in codes:
            look['exposure'] *= .9
        if codes - {'CLIPPED'}:
            if count==spp and minimum==spp and 'CLIPPED' not in codes:
                stop = 'sample_limit'
                break
            count = min(spp,count*2)
            minimum = min(count,minimum*2)
            tolerance = max(1e-6,tolerance*.75)
    _,selected,result = best
    chosen = Path(result['project'])
    if fingerprint(src)!=digest or fingerprint(chosen/'art.json')!=selected['art_sha256']:
        raise ValueError('Scene or art changed after render')
    evidence = dict(scene_sha256=digest,policy=policy,stop=stop,trials=trials,
                    total_samples=sum(t['samples'] for t in trials),
                    total_to_png_s=sum(t['to_png_s'] for t in trials),
                    loop_elapsed_s=perf_counter()-started,
                    selected=selected['attempt'],issues=selected['issues'],delivery_allowed=False)
    save(root/'selection.json',evidence)
    (root/'rounds').mkdir()
    image = root/'rounds/frame1.png'
    shutil.copyfile(result['image'],image)
    shutil.copyfile(chosen/'art.json',root/'art.json')
    shutil.copyfile(chosen/'shot.json',root/'shot.json')
    if fingerprint(image)!=result['image_sha256'] or fingerprint(root/'art.json')!=selected['art_sha256']:
        raise ValueError('Selected render changed during copy')
    return dict(result,image=str(image),selection=str(root/'selection.json'),
                review_required=bool(selected['issues']),stop=stop,attempts=len(trials))


def improve(plan, scene, folder, *, controls=None, previous=None, rounds=6, budget=5000000,
            spp=512, art=None, preset='studio', no_floor=False, render=False):
    from .workflow import reconstruct, accept
    from .release import deliver
    from .plan import prepare
    data = read(plan)
    analysis = prepare(plan)[0]
    if analysis['review_required']:
        return dict(analysis,delivery_allowed=False)
    if 'intent' not in analysis:
        raise ValueError('A confirmed intent is required for graded iteration')
    original = data['intent']
    if isinstance(original,str):
        original = (Path(plan).resolve().parent/original).resolve(strict=True)
    profile = read(controls) if controls else {}
    validate(profile,spp)
    root = Path(folder).resolve()
    status = reconstruct(plan,root,scene=scene,previous=previous,rounds=rounds,budget=budget,
                         spp=spp,art=art,preset=preset,no_floor=no_floor,render=render,
                         improvement=profile)
    if status.get('stage')=='blocked':
        return status
    if status['plan_id']!=analysis['plan_id']:
        raise ValueError('Plan changed during improvement')
    # Leave every visual verdict pending. The same unmodified release gate is
    # run again by the operator after actually reviewing these exact files.
    notes = root/'observations.json'
    accept(root,notes,root/'initial-decision.json')
    gate = deliver(root,notes,intent=original,model=root/'model.glb',check=True)
    save(root/'initial-check.json',gate)
    return dict(status,delivery_allowed=False,requested_level=gate['requested_level'],
                review_required=True,gate=str(root/'initial-check.json'),
                diagnostics=str(root/'diagnosis.json'))
