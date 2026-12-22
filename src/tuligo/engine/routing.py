"""Production intake. Inferred suggestions never stand in for unconfirmed choices."""
import re

from .intent import OPTIONS, _interpret, _signals, NEGATIVE

BRANCHES = {
    'engineering': ('precision', '工程设计与图纸建模'),
    'replica': ('precision', '实物还原'),
    'survey': ('precision', '测绘建模'),
    'history': ('precision', '历史复原'),
    'text': ('creative', '文字原创'),
    'sketch': ('creative', '草稿深化'),
    'concept': ('creative', '多视角美术设定'),
}
PRODUCTS = dict(model='三维模型', still='静帧', video='视频')
QUALITY = dict(Q1='快速预览', Q2='精致展示', Q3='商业级', Q4='影视级')
QUESTIONS = dict(
    branch='哪些地方必须符合图纸、实物或史料，哪些地方可以由我设计？',
    use='这次做好的成果主要用在哪里？', view='观众主要会怎样看它？',
    level='模型本身要做到多精细，需要按哪种依据验收？',
    style='你希望画面呈现什么风格？', priority='你想先看小样，还是先完善关键细节？',
    product='最终需要可复用的三维模型、静帧、视频，还是其中几项？',
    quality='最终画面要达到什么质量？', direction='希望保留哪些自定义美术特征？')
FIELDS = {'branch', 'route', 'product', 'quality', 'lock', 'freedom', 'direction', 'reference_policy'}
PHASES = {
    'precision': ['确定对象及版本','登记原始资料','统一单位与基准','固定独立检查','参数化建模','导出复测','同机位复核','分级验收'],
    'creative': ['提取创作目标','确定自由度','探索设计方向','锁定比例','制作三维实体','材质与摄影','视觉迭代','按成果验收'],
}


def named(values, key):
    if not isinstance(values, list) or any(not isinstance(x,str) or not x.strip() for x in values):
        raise ValueError('Expected named '+key)
    return list(dict.fromkeys(x.strip() for x in values))


def interpret(request, choices):
    if not isinstance(request,str) or not request.strip() or not isinstance(choices,dict):
        raise ValueError('Supply the original request and choices')
    if choices.keys() - FIELDS - OPTIONS.keys() - {'focus'}:
        raise ValueError('Unknown production choice')
    route, branch = choices.get('route'), choices.get('branch')
    if route not in (None,'precision','creative') or (branch is not None and branch not in BRANCHES):
        raise ValueError('Unknown route or branch')
    confirmed = {k:v for k,v in choices.items() if k in OPTIONS or k=='focus'}
    hints = _signals(request)
    # Broad terms such as “按图纸” and “写实” cannot silently decide a grade.
    hints['level'] = []
    for k, label in OPTIONS['level'].items():
        if any(not NEGATIVE.search(request[max(0,m.start()-20):m.start()])
               for m in re.finditer(r'(?<![A-Za-z0-9])'+k+r'(?![A-Za-z0-9])|'+label, request)):
            hints['level'].append(k)
    for k, label in dict(cartoon='卡通', anime='动漫|赛璐璐', painted='手绘风', stopmotion='黏土定格',
                         lowpoly='低多边形风',stylized='风格化写实').items():
        if any(not NEGATIVE.search(request[max(0,m.start()-20):m.start()]) for m in re.finditer(label,request)):
            hints['style'].append(k)
    if 'stylized' in hints['style'] and 'realistic' in hints['style']:
        hints['style'].remove('realistic')
    for k, values in hints.items():
        if k in OPTIONS and len(values)==1 and k not in choices:
            confirmed[k]=values[0]
    if not branch:
        explicit = [k for k,(_,label) in BRANCHES.items() if label in request]
        if len(explicit)==1 and (not route or BRANCHES[explicit[0]][0]==route):
            branch=explicit[0]
    if branch:
        if route and route!=BRANCHES[branch][0]:
            raise ValueError('Branch conflicts with route')
        route = BRANCHES[branch][0]
    products=named(choices.get('product',[]),'product')
    quality=choices.get('quality')
    if any(x not in PRODUCTS for x in products) or quality is not None and quality not in QUALITY:
        raise ValueError('Invalid product or quality')
    locked=named(choices.get('lock',[]),'lock')
    free=named(choices.get('freedom',[]),'freedom')
    if set(locked)&set(free):
        raise ValueError('A locked attribute cannot also be freely changed')
    policy=choices.get('reference_policy','allowed')
    if policy not in ('allowed','no_images','documented'):
        raise ValueError('Invalid reference policy')
    direction=choices.get('direction','')
    if not isinstance(direction,str):
        raise ValueError('Expected an art direction')
    level=confirmed.get('level')
    if level in ('L4','L5') and (route=='creative' or branch=='engineering'):
        raise ValueError('L4/L5 require a separate evidence-based reconstruction. Keep the original task.')
    if level=='L5' and branch and branch!='survey':
        raise ValueError('L5 requires a survey branch with measurements')
    if level=='FILM' and route=='precision':
        raise ValueError('Keep the evidence version. Create a separate approved creative FILM branch.')
    if set(products)=={'model'} and quality:
        raise ValueError('Q grades apply to still or video outputs')
    options={**OPTIONS, 'branch':{k:v for k,(r,v) in BRANCHES.items() if not route or r==route},
             'product':PRODUCTS, 'quality':QUALITY, 'direction':{}}
    missing=[] if branch else ['branch']
    missing.extend(k for k in OPTIONS if k not in confirmed)
    if not products:
        missing.append('product')
    if set(products)-{'model'} and not quality:
        missing.append('quality')
    if confirmed.get('style')=='custom' and not direction.strip():
        missing.append('direction')
    selected={k:v for k,v in confirmed.items() if k in OPTIONS}
    basis={k:'explicit' if k in choices else 'wording' for k in selected}
    spec=dict(route=route,branch=branch,products=products,quality=quality,locked=locked,freedom=free,
              direction=direction,reference_policy=policy,phases=PHASES.get(route,[]))
    if missing:
        k=missing[0]
        ask=dict(field=k,prompt=QUESTIONS[k],options=options[k])
        return dict(schema=2,request=request,choices=choices,selected=selected,basis=basis,
                    production=spec,questions=[ask['prompt']],next_question=ask,review_required=True,
                    focus=named(confirmed.get('focus',hints['focus']),'focus'),text=ask['prompt'])
    full=_interpret(request,confirmed)
    full.update(schema=2,choices=choices,basis=basis,production=spec,next_question=None)
    if level in ('L4','L5','FILM'):
        full['reconstruction_target']='final'
    full['deliverables']=[PRODUCTS[k] for k in products]
    full['text']='\n'.join([BRANCHES[branch][1],*full['text'].splitlines()[:-1],
                           '交付范围 · '+'、'.join(full['deliverables'])+(' · '+quality if quality else '')])
    return full
