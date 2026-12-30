"""Small host-facing contract. No subject classifier, shell execution or automatic review."""
import json
import math
from pathlib import Path

from .intent import OPTIONS, PRESENTATION, load
from .routing import shot_based

ART = {
    'photo': ('实拍观感', '按同机位照片检查透视、遮挡和比例，标明裁切与校正差异',
              '按实物尺度核对倒角、接缝、粗糙度和磨损成因',
              '核对接地、倒影内容、明暗分布和环境密度',
              '放大最容易露馅的局部，与参考并排，记录修正后仍有的差异'),
    'cartoon': ('卡通造型', '轮廓、形体节奏与夸张比例是否符合设定',
                '表情、姿势、接触点和形体转折是否清晰',
                '色块、明暗分组和高光是否服务主体',
                '切换角度与动作后是否仍能识别同一造型'),
    'painted': ('绘画表现', '构图、留白和远近层次是否符合画意',
                '线条、笔触方向和材质疏密是否有主次',
                '色阶与虚实是否支持画面重心',
                '视角改变后检查笔触漂移、轮廓跳变和破坏画意的细节'),
    'custom': ('自定义画面', '按约定的美术方向核对构图和主体',
               '检查图形、文字或造型的辨识度和遮挡',
               '核对配色、层次和方向约束',
               '检查不同角度或时间点的可读性与连贯性'),
}


def criteria(brief):
    style=brief['selected']['style']
    key={'realistic':'photo','anime':'cartoon'}.get(style,style)
    label,*checks=ART.get(key,(OPTIONS['style'][style],PRESENTATION[style],
                              '重点轮廓与空间层次','光线与色彩是否支持指定视觉目标',
                              '对照设计依据，复查局部及跨视角差异'))
    if key!=style:
        checks[0]=PRESENTATION[style]+' '+checks[0]
    if style=='anime':
        label=OPTIONS['style'][style]
    return dict(label=label,style=style,direction=brief['production']['direction'],checks=checks)


def discovery():
    return dict(schema=1,stage='choose',guide='tuligo guide direct',delivery_allowed=False,
        policy='由宿主模型结合原话、附件与用途判断画面目标。沿用已知选择，实质歧义才提问。题材不决定风格。',
        goals=dict(visual='按画面目标逐镜审查',reference='按指定资料和尺寸核验'),
        styles=OPTIONS['style'],levels=dict(L1='概念',L2='标准',L3='细节',FILM='可供特写',L4='依据复原',L5='测绘'),
        example_argv=['tuligo','intent','原始描述','--production','--goal','visual','--style','photo',
                      '--level','FILM','--view','macro','--product','still','--quality','Q3',
                      '--output','intent.json','--json'],
        next_argv=['tuligo','direct','--intent','intent.json','--json'],
        video=dict(guide='tuligo guide storyboard',
                   argv=['tuligo','direct','--timeline','<beats.json>','--json'],
                   example=dict(fps=24,beats=[dict(end_s=2,visual='轮廓展开',camera='固定')]),
                   scope='只做节奏和抽帧计划。无需先建模，已有片段或纯声音修改可单独使用。'),
        limits=['painted 是基础图像处理，专门的水墨笔触需另行制作',
                'custom 只记录方向，不执行用户代码。纯二维动画可沿用外部工作流',
                '静帧机位与视频关键帧分开。视频支持角度、镜头、授权节点、缓动和切镜'],
        exit_codes={'0':'读取阶段与结果','1':'修正输入或依赖','2':'读取 next_question 或 blockers，保留原始任务'})


def _shots(brief, source, span, target, detail):
    """Draft stand-ins in Z-up coordinates. Frame width measured in the target plane."""
    from .cinematography import LOOKS
    if not math.isfinite(span) or span<=0 or any(
            len(p)!=3 or not all(map(math.isfinite,p)) for p in (target,detail)):
        raise ValueError('Use a positive span and finite X Y Z coordinates in metres')
    spec=brief['production']
    def frame(point, width_m, reverse=False, hero=False):
        w,spp=LOOKS[spec['quality'] if hero else 'Q3']
        h=2*round(w*9/32)
        x,y,z=point
        lens=50
        return dict(width=w,height=h,spp=spp,crop=[w//4,h//4,3*w//4,3*h//4],
                    shot=dict(eye_m=[x,y+(1 if reverse else -1)*width_m*lens/36,z],
                              target_m=list(point),sensor_mm=36,lens_mm=lens))
    still='still' in spec['products']
    visual=dict(context=dict(focus='整体构图与轮廓'),
                detail=dict(focus='、'.join(brief['focus']) or '最近可见细节',
                            render=frame(detail,span/5)))
    plan=dict(intent=str(source),visual=visual)
    if still:
        plan['still']=frame(target,span,hero=True)
        visual['context']['use_still']=True
    else:
        visual['context']['render']=frame(target,span)
    if brief['selected']['view']=='orbit':
        visual['reverse']=dict(focus='背面与衔接',render=frame(target,span,True))
    return plan


def direct(*,intent=None,output=None,span_m=None,target_m=None,detail_m=None,
           timeline=None,previous=None,video_plan=None):
    camera=any(v is not None for v in (span_m,target_m,detail_m))
    if timeline is not None:
        if camera or intent is not None:
            raise ValueError('Plan editorial beats separately from --intent and camera drafts')
        from .storyboard import plan_beats
        return plan_beats(timeline,previous,video_plan,output)
    if previous is not None or video_plan is not None:
        raise ValueError('--previous and --video-plan require --timeline')
    if not intent:
        if output or camera:
            raise ValueError('Supply --intent before drafting cameras')
        return discovery()
    source=Path(intent).resolve(strict=True)
    brief=load(source)
    if brief['schema']!=2:
        raise ValueError('Use intent --production for a production brief')
    spec=brief['production']
    result=dict(schema=1,delivery_allowed=False,production=spec,selected=brief['selected'],
                basis=brief['basis'],focus=brief['focus'],review_required=brief['review_required'])
    if 'video' in spec['products']:
        result['video']=discovery()['video']
    if brief['review_required']:
        if output or camera:
            raise ValueError('Resolve the pending choice first. Run direct --intent FILE --json')
        q=brief['next_question']
        if q['field']=='goal':
            q=dict(q,prompt='希望按哪个画面方向审片，或有哪些地方必须依据资料核验？',
                   options=discovery()['goals'])
        return dict(result,stage='question',next_question=q,next_argv=['tuligo','intent','--from-file',
                    str(source),'--'+q['field'],'<value>','--output','<new.json>','--json'])
    result.update(stage='plan',target=criteria(brief),guide='tuligo guide production')
    if not shot_based(spec):
        if output or camera:
            raise ValueError('Shot drafts require a visual brief. Keep the existing evidence project.')
        return dict(result,next_argv=['tuligo','pipeline','--intent',str(source),'--json'])
    result['guide']='tuligo guide direct'
    result['scope']='按目标平面估算，须替换构图、焦点和检查区域。静帧预演不生成视频轨迹。'
    result['required_for_build']=['scene / assembly / forge / template / sculta / master','sources']
    if spec['branch']=='history':
        result['required_for_build'].append('period')
    if 'video' in spec['products']:
        result['required_for_build'].append('video (fps, keyframes, crop)')
    if not camera and not output:
        return dict(result,next_argv=['tuligo','direct','--intent',str(source),'--span-m','<width>',
                     '--target-m','<x>','<y>','<z>','--detail-m','<x>','<y>','<z>',
                     '--output','<shots.json>','--json'])
    if span_m is None or target_m is None or detail_m is None:
        raise ValueError('Supply --span-m, --target-m X Y Z and --detail-m X Y Z')
    from .film_scene import preview_plan
    plan=_shots(brief,source,span_m,target_m,detail_m)
    budget=preview_plan(plan,brief)
    result.update(stage='shot_plan',plan=plan,visual=budget['visual'],blockers=budget['blockers'],
                  review_required=budget['review_required'])
    if output:
        with Path(output).open('x',encoding='utf8') as stream:
            json.dump(plan,stream,ensure_ascii=False,indent=2,allow_nan=False)
        result.update(output=str(output),next_argv=['tuligo','pipeline',str(output),'--json'])
    return result
