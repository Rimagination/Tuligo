"""Shot planning and review evidence for cinematic reconstructions."""
import math

from . import cinematography as cinema
from .camera import basis, read
from .production_checks import table, text
from .scan import scan


def review_brief(brief,view):
    if view.get('deliver'):
        return brief
    # Internal stills are evidence, never additional products or a change to the user's Q grade.
    return dict(brief,production=dict(brief['production'],quality='Q3'))


def preview_plan(doc,brief):
    """Camera planning has no scene, renderer or measurement dependency."""
    if set(doc)-{'intent','visual','still'}:
        raise ValueError('Before modeling supply intent, visual and optionally still')
    media={}
    if 'still' in doc:
        if 'still' not in brief['production']['products']:
            raise ValueError('Unrequested still')
        media['still']=cinema.settings('still',doc['still'],brief)
    blockers=[]
    views=plan(doc,brief,media,blockers)
    return dict(stage='shot_plan',visual=views,blockers=blockers,review_required=bool(blockers),
                delivery_allowed=False,scope='Nominal projection at the target plane. No model has been checked.')


def plan(doc, brief, media, blockers):
    """Plan projected detail sizes at the subject plane before building geometry."""
    views=table(doc.get('visual',{}),'visual')
    if len({k.casefold() for k in views})!=len(views) or any(k.endswith('.') for k in views):
        raise ValueError('Use distinct view names without trailing periods')
    result={}
    for key,view in views.items():
        if set(view)-{'focus','details_mm','render','use_still','deliver','lighting'} or not text(view.get('focus')):
            raise ValueError('Describe the visible subject of '+key)
        if 'lighting' in view:
            light=view['lighting']
            if ('render' not in view or not isinstance(light,dict) or not light
                    or set(light)-{'exposure','sky_radiance'}
                    or any(type(v) not in (float,int) or not math.isfinite(v) or v<=0 for v in light.values())):
                raise ValueError('Use positive exposure or sky_radiance on a separately rendered view')
        if 'deliver' in view and (type(view['deliver']) is not bool or 'render' not in view
                                  or 'still' not in brief['production']['products'] or 'still' not in media):
            raise ValueError('Additional stills require a requested still and a separate render')
        if view.get('use_still') is True and 'render' not in view and 'still' in media:
            stage='still'
            cfg=doc[stage]
        elif 'use_still' not in view and 'render' in view:
            stage='film-'+key
            cfg=view['render']
            media[stage]=cinema.settings('still',cfg,review_brief(brief,view))
        else:
            raise ValueError('Use one render or the requested still for '+key)
        opts=media[stage]
        shot=opts['shot']
        if not shot or not cfg.get('crop') or opts['backend']!='trace':
            raise ValueError('Use an explicit perspective shot, trace and a critical crop for '+key)
        eye,axes=basis(shot)
        distance=math.dist(eye,shot['target_m'])
        focal=opts['width']*shot['lens_mm']/shot['sensor_mm']
        ppm=focal/distance
        features=view.get('details_mm',{})
        if not isinstance(features,dict) or any(not text(k) or type(v) not in (int,float)
                or not math.isfinite(v) or v<=0 for k,v in features.items()):
            raise ValueError('Expected named positive feature sizes in mm')
        result[key]=dict(stage=stage,focus=view['focus'],width=opts['width'],height=opts['height'],
                         eye_m=eye.tolist(),direction=axes[:,2].tolist(),target_distance_m=distance,
                         relative_focal_length=shot['lens_mm']/shot['sensor_mm'],
                         pixels_per_m_at_target=ppm,details_px={k:v*ppm/1000 for k,v in features.items()})
    if not {'context','detail'}<=result.keys():
        blockers.append('Plan visual.context and visual.detail with a subject, camera and crop')
    elif not distinct(result['context'],result['detail']):
        blockers.append('Use a distinct close shot with greater subject magnification')
    if brief['selected']['view']=='orbit':
        if 'reverse' not in result:
            blockers.append('Include a reverse view for an orbit')
        elif 'context' in result and sum(a*b for a,b in zip(
                result['context']['direction'],result['reverse']['direction']))>=0:
            blockers.append('An orbit needs a view from the opposite side')
    return result


def distinct(wide, close):
    # Changing output resolution or moving the target along an identical ray is not a new view.
    def magnification(view):
        return view['relative_focal_length']/view['target_distance_m']
    return (magnification(close)>magnification(wide)
            and (math.dist(wide['eye_m'],close['eye_m'])>1e-6
                 or math.dist(wide['direction'],close['direction'])>1e-6
                 or not math.isclose(wide['relative_focal_length'],close['relative_focal_length'])))


def inspect(scene,root,qa):
    from .workflow import _review_items
    path=root/'scan.json'
    # The sweep counts triangles again for each overlapping assembly.
    triangles=qa['geometry'].get('stats',{}).get('triangles',0)
    scan(scene,report=path,budget=max(5_000_000,min(125_000_000,triangles*128)))
    return _review_items(read(path),qa)


def criteria(record):
    brief=record['intent']
    if brief['production'].get('goal')=='visual':
        from .direction import criteria as art_criteria
        target=art_criteria(brief)
        items=['创作依据、推定和设计的界线','各机位的细节分配与取舍',
               '对照画面目标，说明最明显的偏差、修正与复拍结果']
        for name,view in record['visual'].items():
            for risk in target['checks']:
                items.append(f"{name} · {view['focus']} · {risk}")
        items.extend('几何复查 · '+key for key in record['findings'])
        return items
    items=['史料已知、比例推定与美术补全的界线','近中远景的细节分配、共用资产与个体差异',
           '对照真实参考，记录最显眼的失真、修正和复拍结果']
    for name,view in record['visual'].items():
        for risk in ('结构承接、轮廓、进深与尺度','分缝、材质响应、磨损与重复纹理',
                     '环境反射、接地、光影方向与曝光','原尺寸局部与真实参考仍有何差异'):
            items.append(f"{name} · {view['focus']} · {risk}")
    items.extend('几何复查 · '+key for key in record['findings'])
    return items


def verify(root,record):
    from .diagnose import frame_metrics
    from .workflow import _review_items
    doc=record['plan']
    brief=record['intent']
    issues=[]
    media={k:cinema.settings(k,doc[k],brief) for k in ('still','video') if k in doc}
    views=plan(doc,brief,media,issues)
    if views!=record['visual']:
        raise ValueError('Shot plan changed')
    qa=read(root/'quality.json')
    findings=read(root/'scan.json')
    if (not qa['passed'] or qa['scene_sha256']!=record['files']['model.glb']
            or not findings['complete'] or findings['scene_sha256']!=qa['scene_sha256']
            or record['findings']!=_review_items(findings,qa)):
        issues.append('Model or assembly checks incomplete')
    seen=set()
    for key,view in views.items():
        stage=view['stage']
        info=record['media'].get(stage)
        filename=stage+'/000000.png'
        if not info or info['backend']!='trace' or stage+'/crop-000000.png' not in record['files']:
            issues.append('Missing rendered review for '+key)
            continue
        metrics=frame_metrics(root/filename)
        if (info['sha256']!=record['files'][filename] or metrics!=info['checkpoints']['0']['display']
                or info['sha256'] in seen):
            issues.append('Duplicate or inconsistent photographic evidence for '+key)
        seen.add(info['sha256'])
        issues.extend(info['blockers'])
    return issues
