"""Route-specific builds and independent, versioned gates for model, still and movie."""
from pathlib import Path
import hashlib
import json
import shutil

from . import authoring, cinematography as cinema, film_scene, pipeline, solids
from .camera import read,save
from .quality import fingerprint,validate
from .intent import load
from .routing import shot_based
from .requirements import review_items
from .production_checks import inputs,measure,text
from .. import __version__


def identity(data):
    return hashlib.sha256(json.dumps(data,sort_keys=True,allow_nan=False,
                                     separators=(',',':')).encode()).hexdigest()


def _link(folder):
    root=Path(folder).resolve(strict=True)
    data=read(root/'production.json')
    if identity(data['record'])!=data['id']:
        raise ValueError('Production record changed')
    record=data['record']
    for name,digest in record['files'].items():
        path=(root/name).resolve(strict=True)
        if not path.is_relative_to(root) or fingerprint(path)!=digest:
            raise ValueError('Changed production file: '+name)
    for entry in record['inputs']['files'].values():
        if fingerprint(Path(entry['path']))!=entry['sha256']:
            raise ValueError('Changed source: '+entry['path'])
    if 'pipeline' in record or 'pipeline.json' in record['files']:
        if ('pipeline' not in record or 'pipeline.json' not in record['files']
                or read(root/'pipeline.json')!=pipeline.receipt(record)):
            raise ValueError('Production pipeline receipt disagrees')
    return data


def substitute(data,values):
    if isinstance(data,list):
        return [substitute(v,values) for v in data]
    if isinstance(data,dict):
        return {k:substitute(v,values) for k,v in data.items()}
    if isinstance(data,str) and data.startswith('@'):
        return values[data[1:]]
    return data


def _compile(plan, previous=None, master=None):
    path=Path(plan).resolve(strict=True)
    doc=read(path)
    base=path.parent
    if set(doc)-{'intent','scene','template','assembly','forge','parameters','checks','sources','datum',
                 'modifiers','surfaces','sculta','visual',
                 'period','state','design_scale_m','still','video','art','changes','parts','master','reconstruction'}:
        raise ValueError('Unexpected production fields')
    brief=load(base/doc['intent'])
    if brief['schema']!=2 or brief['review_required']:
        raise ValueError('Complete the production conversation first')
    spec=brief['production']
    registry=inputs(doc,base,brief)
    blockers=registry['blockers']
    sources=registry['files']
    modes=set(doc)&pipeline.BUILDERS.keys()
    if len(modes)!=1:
        raise ValueError('Choose one scene, template, assembly, forge, sculta or master')
    mode=modes.pop()
    if 'intent' in sources or any(k.startswith('file.') for k in sources):
        raise ValueError('Reserved source name')
    def file(key):
        p=(base/doc[key]).resolve(strict=True)
        sources['file.'+key]=dict(path=str(p),sha256=fingerprint(p))
        return p
    if load(file('intent'))!=brief:
        raise ValueError('Intent changed')
    if set(doc)&{'still','video'} != set(spec['products'])-{'model'}:
        raise ValueError('Specify settings for exactly the requested media')
    media={item:cinema.settings(item,doc[item],brief) for item in ('still','video') if item in doc}
    visual=shot_based(spec)
    if visual and 'reconstruction' in doc:
        raise ValueError('Use visual shots and optional locked checks. Keep reference reconstruction separate.')
    if 'visual' in doc and not visual:
        raise ValueError('Visual shot planning requires --goal visual or cinematic')
    if visual:
        shots=film_scene.plan(doc,brief,media,blockers)
    if 'art' in doc:
        file('art')
    if 'reconstruction' in doc:
        from .plan import prepare
        analysis=prepare(file('reconstruction'))[0]
        binding=analysis.get('intent',{})
        if (binding.get('production')!=spec or binding.get('choices')!=brief['choices']
                or binding.get('request')!=brief['request']):
            blockers.append('Reconstruction must bind this exact original production intent')
        blockers.extend(analysis['blockers'])
        registry['reconstruction_id']=analysis.get('plan_id')
    parent=None
    delta={}
    prior=None
    if mode=='master':
        if not text(doc.get('changes')) or spec['route']!='creative':
            raise ValueError('Describe authorized presentation changes in a creative version')
        master=base/doc['master']
    if previous and master:
        raise ValueError('Choose a previous version or a master')
    if previous or master:
        p=Path(previous or master).resolve(strict=True)
        before=_link(p)
        prior=before['record']
        relation='previous' if previous else 'master'
        parent=dict(path=str(p),id=before['id'],relation=relation)
        old=prior['plan']
        if previous:
            if prior['intent']!=brief:
                raise ValueError('Changed request needs a separate project')
            for k in ('checks','sources','period','datum','state','reconstruction','design_scale_m'):
                if old.get(k)!=doc.get(k):
                    raise ValueError('Start a new evidence series for changed '+k)
            if not text(doc.get('changes')):
                raise ValueError('Describe the edit')
            for k in spec['locked']:
                if old.get('parameters',{}).get(k)!=doc.get('parameters',{}).get(k):
                    raise ValueError('Changed locked parameter: '+k)
        elif spec['route']!='creative' or not text(doc.get('changes')):
            raise ValueError('Separate creative branch requires authorized changes')
        elif set(prior['intent']['production']['locked']) & set(spec['freedom']):
            raise ValueError('A master lock conflicts with the requested creative freedom')
        delta={k:dict(before=old.get(k),after=doc.get(k)) for k in sorted(old.keys()|doc.keys())
               if doc.get(k)!=old.get(k)}
    recipe=None
    if mode=='template':
        recipe=authoring.recipe(doc['template'],registry['values_m'],brief)
    elif mode in ('forge','assembly'):
        recipe=substitute(read(file(mode)),registry['values_m'])
        if 'edits' in recipe:
            raise ValueError('One model per revision. Use --previous for the next edit.')
    elif mode=='scene':
        file('scene')
    elif mode=='sculta':
        recipe=solids.prepare(file(mode),registry['values_m'])
    if 'parts' in doc:
        if not isinstance(doc['parts'],dict):
            raise ValueError('Use named part bindings')
        for k,source in doc['parts'].items():
            if source not in doc.get('sources',{}):
                raise ValueError('Unregistered part source: '+k)
    record=dict(plan=doc,intent=brief,mode=mode,recipe=recipe,inputs=registry,parent=parent,
                changes=delta,version=__version__)
    if visual:
        record['visual']=shots
    modifiers=substitute(doc['modifiers'],registry['values_m']) if 'modifiers' in doc else None
    if 'modifiers' in doc and modifiers is None:
        raise ValueError('Use named modifier stacks')
    record['pipeline']=pipeline.compile_graph(record,media,modifiers)
    return record


def _model(record,root,verify,gpu_mesh=False):
    from .. import api
    mode=record['mode']
    path=root/'model.glb'
    recipe=record['recipe']
    sources=record['inputs']['files']
    parent=record['parent']
    art=None
    build={}
    if mode in ('template','forge'):
        native=recipe
        # Warm edit: change named geometry/materials only. Verify against an independent build.
        if parent and parent['relation']=='previous':
            old=_link(parent['path'])['record']
            if old['mode'] in ('template','forge'):
                prev=old['recipe']
                if (all(prev[k].keys()==recipe[k].keys() for k in ('parts','materials'))
                        and all(set(v)==set(recipe[k][name]) and v.get('type')==recipe[k][name].get('type')
                                for k in ('parts','materials') for name,v in prev[k].items())):
                    edit={k:{n:{field:x for field,x in v.items() if x!=prev[k][n][field]}
                             for n,v in recipe[k].items() if prev[k][n]!=v}
                          for k in ('parts','materials')}
                    native=dict(prev,edits=[edit])
        report=api.forge(native,root/'native',verify=verify,gpu_mesh=gpu_mesh)
        frames=read(report['report'])['frames']
        chosen=frames[-1]
        build={k:chosen[k] for k in ('parts_rebuilt','materials_baked','geometry_s','total_s','gpu_parts','gpu_vertices','device_setup_s') if k in chosen}
        build.update(verified=verify,frames=len(frames))
        if len(frames)>1 and frames[0]['sha256']!=old['files']['model.glb']:
            raise ValueError('Previous native recipe no longer reproduces its model')
        shutil.copyfile(root/'native'/chosen['model'],path)
        art=read(root/'native/art.json')
        if mode=='template' and any(p['type'] in ('turned','upholstery') for p in recipe['parts'].values()):
            from .atelier import lighting
            art=lighting(record['plan']['template'],recipe['materials'])
    elif mode=='assembly':
        report=api.model(recipe,path)
        if 'fusion' in report:
            build['fusion']=report['fusion']
        if 'contacts' in report:
            build['contacts']=report['contacts']
    elif mode=='sculta':
        build=solids.build(recipe,root,verify)
    elif mode=='master':
        src=Path(parent['path'])
        shutil.copyfile(src/'model.glb',path)
        if (src/'art.json').exists():
            art=read(src/'art.json')
    else:
        shutil.copyfile(sources['file.scene']['path'],path)
    if 'file.art' in sources:
        art=read(sources['file.art']['path'])
    if record['pipeline']['assets']:
        art=art or {}
        art.setdefault('pbr',{}).update(record['plan']['surfaces'])
        save(root/'assets.lock.json',record['pipeline']['assets'])
    if art:
        save(root/'art.json',art)
    if recipe:
        save(root/'recipe.json',recipe)
    return build,art


def criteria(record):
    doc=record['plan']
    brief=record['intent']
    spec=brief['production']
    fields=['设计约束与来源','模型覆盖及不可见区域','风格与美术方向']
    fields+=['保留 · '+k for k in spec['locked']]
    fields+=['来源 · '+k for k in doc.get('sources',{})]
    fields+=['构件 · '+k for k in doc.get('parts',{})]
    for step in record.get('pipeline',{}).get('stages',[]):
        fields+=['形变与相邻构件 · '+k for k in step.get('modifiers',{})]
    fields+=['材质与尺度 · '+k for k in doc.get('surfaces',{})]
    fields+=['特征 · '+k for k in brief['focus']]
    if spec['route']=='precision':
        fields+=['坐标、单位与适用工况','尺寸与误差表']
    else:
        fields+=['授权的设计范围','剪影、接触和跨视角一致性']
    if spec['branch']=='history':
        fields+=['时期、推定与缺证范围']
    if 'visual' in record:
        fields.extend(film_scene.criteria(record))
    if record['parent']:
        fields+=['母版与改动范围']
    for product in spec['products']:
        if product=='model':
            fields.append('模型 · 层级、可编辑性与用途')
            continue
        for q,items in cinema.CHECKS.items():
            fields.extend(product+' · '+x for x in items)
            if q==spec['quality']:
                break
        if product=='video':
            fields+=['视频 · 实际播放与节奏','视频 · 闪烁、穿帮及连续性']
            if doc['video'].get('temporal'):
                fields.append('视频 · 滤波前后细节和运动残影')
            fields+=['视频 · 关键帧 '+str(k['frame']) for k in doc['video']['keyframes']]
    return fields


def _same_scene(record,kind,digest,art):
    parent=record['parent']
    if not parent or parent['relation']!='previous':
        return None
    root=Path(parent['path'])
    old=_link(root)['record']
    if (old['version']!=record['version'] or old['files']['model.glb']!=digest or
            old.get('accelerators')!=record.get('accelerators') or
            old.get('pipeline',{}).get('assets')!=record['pipeline']['assets'] or
            kind not in old['media'] or old['intent']!=record['intent']):
        return None
    if (read(root/'art.json') if 'art.json' in old['files'] else None)!=(art or None):
        return None
    a=cinema.settings(kind,old['plan'][kind],old['intent'])
    b=cinema.settings(kind,record['plan'][kind],record['intent'])
    poses=a.pop('frames')
    b.pop('frames')
    return (root/kind,poses) if a==b else None


def _shot_dependencies(root, art):
    """Identify the installed renderer without building anything on a cache probe."""
    import subprocess
    from . import aec_release, proof, revisions
    from PIL import __version__ as pillow
    env=proof.environment(proof.options([str(root)]))
    folder=Path(env['CARGO_TARGET_DIR']).resolve()/'release'
    stamp=folder/'.aec-release-v1.json'
    if not stamp.is_file():
        return None
    try:
        saved=read(stamp)
        if not isinstance(saved,dict) or saved.get('inputs')!=aec_release.inputs(proof.RT,env):
            return None
        device=revisions.device()
        if not device:
            return None
        # Use the same implicit assets, material channels, sky, shaders, Python modules
        # and executables as proof. A revision-local lock has no portable pathname.
        _,_,deps=proof.assets(root,{},art or {},folder)
        for tool in ('waterframe','proofs'):
            name=tool+aec_release.SUFFIX
            if deps[str(folder/name)]!=saved['binaries'][name]:
                return None
        lock=deps.pop(str(root/'assets.lock.json'),None)
        flags={k:v for k,v in env.items() if k.startswith(('AEC_', 'TULIGO_', 'VK_', 'CUDA_', 'OIDN_'))}
        return identity([device,pillow,flags,saved,lock,deps])
    except (OSError,KeyError,TypeError,ValueError,subprocess.CalledProcessError):
        return None


def _reuse_still(record,old,root,stage,cfg,look,brief,digest):
    """Reuse only a whole verified shot, never its verdict, execution or timing."""
    if not old or not record.get('shot_dependencies'):
        return None
    prior=old.get('media',{}).get(stage)
    if (not prior or prior['blockers'] or prior['frames']!=1 or prior['backend']!='trace'
            or old.get('shot_dependencies')!=record['shot_dependencies']
            or old['files']['model.glb']!=digest or old['version']!=record['version']
            or old['intent']!=record['intent'] or old.get('accelerators')!=record.get('accelerators')
            or old['pipeline']['assets']!=record['pipeline']['assets']):
        return None
    parent=record['parent']
    src=Path(parent['path'])
    art=read(src/'art.json') if 'art.json' in old['files'] else {}
    if stage=='still':
        previous=old['plan']['still']
    else:
        view=old['plan']['visual'][stage.removeprefix('film-')]
        previous=view['render']
        art.update(view.get('lighting',{}))
        if film_scene.review_brief(old['intent'],view)!=brief:
            return None
    if previous!=cfg or art!=(look or {}):
        return None
    names=['000000.png','crop-000000.png']
    proof=prior['checkpoints']['0']
    if brief['production']['quality']=='Q4':
        names.extend(['before-000000.png','after-000000.png'])
        if not {'before','after','filter_change'}<=proof.keys():
            return None
    if any(stage+'/'+n not in old['files'] for n in names):
        return None
    from .diagnose import frame_metrics
    dest=root/stage
    dest.mkdir()
    for name in names:
        shutil.copyfile(src/stage/name,dest/name)
        if fingerprint(dest/name)!=old['files'][stage+'/'+name]:
            raise ValueError('Shot changed while copying: '+stage)
    measured=frame_metrics(dest/names[0])
    if measured!=proof['display'] or measured['image_sha256']!=prior['sha256']:
        raise ValueError('Inconsistent shot evidence: '+stage)
    result=dict(prior,reused_frames=[0],resident_frames=0,reused_from=parent['id'],
                blockers=cinema.photographic_issues(brief,'still',measured))
    result.pop('execution',None)
    return result

def _audit(record,root):
    doc=record['plan']
    values=record['inputs']['values_m']
    audit=measure(root/'model.glb',doc.get('checks',{}),values,surfaces=doc.get('surfaces'))
    issues=['Measurement outside tolerance: '+k for k in audit['failed']]
    geometry=audit['geometry']
    for k in doc.get('parts',{}):
        if k not in geometry:
            issues.append('Missing documented component '+k)
    parent=record.get('parent')
    if parent:
        base=_link(parent['path'])
        if parent['id']!=base['id']:
            raise ValueError('Parent version changed')
        prev=base['record']
        before=prev['measurements']['geometry']
        changes=sorted(k for k in before.keys()|geometry.keys() if geometry.get(k)!=before.get(k))
        audit['changed_nodes']=changes
        audit['repeat_checks']=[k for k,r in audit['results'].items() if set(r['nodes']) & set(changes)]
        protected=set(prev['intent']['production']['locked'])|set(record['intent']['production']['locked'])
        if parent['relation']=='master':
            if record['mode']=='master' and fingerprint(root/'model.glb')!=prev['files']['model.glb']:
                issues.append('Master copy changed')
            protected.update(set(before)-set(record['intent']['production']['freedom']))
        for key in sorted(set(changes)&protected):
            issues.append('Locked geometry changed: '+key)
    return audit,issues


def _configured(plan,previous,master,gpu_mesh,sobol,oidn_shared,adaptive_min):
    record=_compile(plan,previous,master)
    if gpu_mesh or sobol or oidn_shared or adaptive_min is not None:
        if adaptive_min is not None:
            for step in record['pipeline']['stages']:
                if step.get('backend')=='trace' and (type(adaptive_min) is not int or not 16<=adaptive_min<=step['spp']):
                    raise ValueError('Adaptive minimum must be between 16 and the sample ceiling')
        if oidn_shared and (not Path(oidn_shared).is_absolute() or not Path(oidn_shared).is_file()):
            raise ValueError('Provide an absolute path to a trusted OIDN 2.x library')
        record['accelerators']=dict(gpu_mesh=gpu_mesh,sobol=sobol,adaptive_min=adaptive_min,
            oidn_sha256=fingerprint(Path(oidn_shared)) if oidn_shared else None)
        pipeline.configure_trace(record['pipeline'],record['accelerators'])
    return record


def produce(plan=None,folder=None,*,check=False,previous=None,master=None,verify=False,example=None,
            gpu_mesh=False,sobol=False,oidn_shared=None,adaptive_min=None):
    if example:
        if any((plan,folder,check,previous,master,verify,gpu_mesh,sobol,oidn_shared,adaptive_min is not None)):
            raise ValueError('Use --example alone')
        return authoring.example(example)
    if not plan or bool(check)==bool(folder):
        raise ValueError('Supply PLAN and either --check or a new revision folder')
    inputs=(plan,previous,master,gpu_mesh,sobol,oidn_shared,adaptive_min)
    record=_configured(*inputs)
    spec=record['intent']['production']
    doc=record['plan']
    issues=record['inputs']['blockers'].copy()
    result=dict(route=spec['route'],branch=spec['branch'],products=spec['products'],quality=spec['quality'],
                level=record['intent']['selected']['level'],delivery_allowed=False,blockers=issues,
                review_required=bool(issues),phases=spec['phases'],checks=list(doc.get('checks',{})))
    result['pipeline']=record['pipeline']
    if 'visual' in record:
        result['visual']=record['visual']
    if 'accelerators' in record:
        result['accelerators']=record['accelerators']
    if check:
        return result
    root=Path(folder).resolve()
    root.mkdir(parents=True,exist_ok=False)
    build,art=_model(record,root,verify,gpu_mesh)
    scene=root/'model.glb'
    digest=fingerprint(scene)
    qa=validate(scene)
    if not qa['passed']:
        issues.append('GLB validation failed')
    audit,failures=_audit(record,root)
    issues.extend(failures)
    save(root/'inspection.json',audit)
    save(root/'quality.json',qa)
    if 'visual' in record:
        findings=film_scene.inspect(scene,root,qa)
        if not read(root/'scan.json')['complete']:
            issues.append('Assembly scan incomplete')
    save(root/'intent.json',record['intent'])
    save(root/'plan.json',doc)
    media={}
    # Stop expensive work when the geometry itself is known to fail.
    if not failures and qa['passed']:
        previous_shots=None
        if 'visual' in record:
            record['shot_dependencies']=_shot_dependencies(root,art)
            if previous and not verify and record['shot_dependencies']:
                previous_shots=_link(previous)['record']
        for step in record['pipeline']['stages']:
            kind=step['id']
            if 'visual' in record and (kind=='still' or kind.startswith('film-')):
                view={} if kind=='still' else doc['visual'][kind.removeprefix('film-')]
                look={**(art or {}),**view['lighting']} if 'lighting' in view else art
                brief=record['intent'] if not view else film_scene.review_brief(record['intent'],view)
                cfg=doc[kind] if not view else view['render']
                info=_reuse_still(record,previous_shots,root,kind,cfg,look,brief,digest)
                if info is None:
                    info=cinema.render('still',cfg,scene,root/kind,brief,look,
                                       gpu_edits=gpu_mesh and kind=='still',sobol=sobol,
                                       oidn_shared=oidn_shared,adaptive_min=adaptive_min)
                media[kind]=info
                issues.extend(info['blockers'])
            elif kind in ('still','video'):
                reuse=_same_scene(record,kind,digest,art)
                info=cinema.render(kind,doc[kind],scene,root/kind,record['intent'],art,previous=reuse,
                                   gpu_edits=gpu_mesh,sobol=sobol,oidn_shared=oidn_shared,adaptive_min=adaptive_min)
                media[kind]=info
                issues.extend(info['blockers'])
        if record.get('shot_dependencies') and _shot_dependencies(root,art)!=record['shot_dependencies']:
            raise ValueError('Renderer or assets changed while building the shots')
    dependencies=record.pop('shot_dependencies',None)
    if _configured(*inputs)!=record or fingerprint(scene)!=digest:
        raise ValueError('Production inputs changed during processing')
    if dependencies:
        record['shot_dependencies']=dependencies
    if 'visual' in record:
        record['findings']=findings
    files={p.relative_to(root).as_posix():fingerprint(p) for p in root.rglob('*')
           if p.is_file() and 'native' not in p.relative_to(root).parts}
    record.update(files=files,build=build,measurements=audit,media=media,blockers=issues)
    save(root/'pipeline.json',pipeline.receipt(record))
    files['pipeline.json']=fingerprint(root/'pipeline.json')
    revision=identity(record)
    save(root/'production.json',dict(id=revision,record=record))
    review=dict(id=revision,items={k:dict(status='pending',note='') for k in criteria(record)})
    for key,item in record.get('findings',{}).items():
        review['items']['几何复查 · '+key]=item
    save(root/'review.json',review)
    result.update(folder=str(root),id=revision,model=str(scene),scene_sha256=digest,build=build,
                  stage='blocked' if issues else 'awaiting_review',review_required=True,
                  measurements=audit['results'],media={k:v['file'] for k,v in media.items()})
    if 'reconstruction' in doc and not issues:
        from .workflow import reconstruct
        study=reconstruct(record['inputs']['files']['file.reconstruction']['path'],root/'revision',
                          scene=scene,target=record['intent']['reconstruction_target'],
                          art=art,
                          render=(record['intent']['reconstruction_target']=='final' or
                                  record['intent']['selected']['style'] in ('realistic','photo','cinema')),
                          spp=doc.get('still',{}).get('spp',64))
        result['reconstruction']=dict(stage=study.get('stage'),blockers=study.get('blockers',[]))
    return result


def approval(folder,notes,brief,status,analysis):
    """Recheck original bytes, requested scope and independent observations at release."""
    root=Path(folder).resolve(strict=True)
    data=_link(root)
    record=data['record']
    doc=record['plan']
    spec=brief['production']
    if record['intent']!=brief or record['files']['model.glb']!=status['scene_sha256']:
        raise ValueError('Wrong production intent or scene')
    if read(root/'intent.json')!=brief or read(root/'plan.json')!=doc:
        raise ValueError('Production metadata changed')
    if 'reconstruction_id' in record['inputs'] and record['inputs']['reconstruction_id']!=analysis['plan_id']:
        raise ValueError('Reconstruction plan differs from the production plan')
    review=read(notes)
    if review.get('id')!=data['id']:
        raise ValueError('Production review belongs to another version')
    issues=record['blockers'].copy()
    issues.extend(record['inputs']['blockers'])
    audit,failures=_audit(record,root)
    issues.extend(failures)
    if audit!=record['measurements'] or read(root/'inspection.json')!=audit:
        raise ValueError('Production measurements disagree')
    issues.extend(review_items(criteria(record),review.get('items'),'production'))
    by_source=record['inputs']['files']
    visual=shot_based(spec)
    if visual:
        issues.extend(film_scene.verify(root,record))
        for key,finding in record['findings'].items():
            if review['items']['几何复查 · '+key].get('finding')!=finding['finding']:
                raise ValueError('Edited geometry finding: '+key)
    if not visual and spec['reference_policy']=='no_images' and analysis.get('views'):
        # Independently authored dimensional drawings are allowed for internal QA only.
        if any(v.get('origin')!='concept' for v in analysis['views']):
            issues.append('Only independent design drawings may serve as internal QA for a text-only request')
    if brief['selected']['level']=='L5':
        survey=status['intent']['survey']
        if survey['document_sha256'] not in {by_source[k]['sha256'] for k,v in doc['sources'].items()
                                              if v['origin']=='survey'} or survey['datum']!=doc['datum']:
            issues.append('Survey record or datum differs')
    if not visual and (spec['branch']=='concept' or brief['selected']['level']=='FILM'):
        refs={by_source[k]['sha256'] for k,v in doc['sources'].items()
              if k in by_source and v['origin'] in ('sketch','generated','concept','drawing','documented')}
        if len(refs & {v['image_sha256'] for v in analysis['views']})<2:
            issues.append('Link the reviewed design images to the production sources')
    files={}
    requested=[(k,k,doc[k]) for k in ('still','video') if k in spec['products']]
    if visual:
        requested.extend(('film-'+name,'still',view['render'])
                         for name,view in doc['visual'].items() if view.get('deliver'))
    for k,kind,cfg in requested:
        item=record['media'].get(k)
        if not item:
            issues.append('Missing requested '+k)
            continue
        opts=cinema.settings(kind,cfg,brief)
        issues.extend(item['blockers'])
        if spec['quality']=='Q4':
            expected={str(v['frame']) for v in cfg['keyframes']} if kind=='video' else {'0'}
            if set(item['checkpoints'])!=expected:
                issues.append('Q4 requires evidence for each requested shot')
            for index,proof in item['checkpoints'].items():
                if index not in expected:
                    continue
                base=f'{k}/{int(index):06d}.png'
                paths=[f'{k}/{prefix}-{int(index):06d}.png' for prefix in ('before','after','crop')]
                if (not {'filter_change','before','after','display'}<=proof.keys()
                        or any(p not in record['files'] for p in paths)
                        or proof['display']['image_sha256']!=record['files'].get(base)):
                    issues.append('Q4 requires matched denoising evidence')
                    continue
                if kind=='still' and brief['selected']['style'] in ('photo','realistic','cinema'):
                    from .diagnose import frame_metrics
                    measured=frame_metrics(root/base)
                    if measured!=proof['display'] or proof['after']!=measured:
                        issues.append('Photographic proof differs from the finished still')
                    issues.extend(cinema.photographic_issues(brief,kind,measured))
        name=k+('/clip.mp4' if kind=='video' else '/000000.png')
        if record['files'][name]!=item['sha256'] or item['frames']!=len(opts['frames']):
            raise ValueError('Wrong media version')
        if kind=='video':
            cinema.probe(root/name,opts['width'],opts['height'],cfg['fps'],len(opts['frames']))
        files[name]=item['sha256']
    return list(dict.fromkeys(issues)),files,dict(id=data['id'],review=review,measurements=audit,scope=spec,
                            sources=doc.get('sources',{}),media=record['media'])
