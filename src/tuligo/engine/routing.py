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
FIELDS = {'branch', 'route', 'product', 'quality', 'lock', 'freedom', 'direction', 'reference_policy', 'goal'}
FILM_WORDING = r'(?:电影化|影视级|电影级)(?:的)?(?:历史)?(?:复原|重建|重构)|(?:影视级|电影级)(?:建模|模型)'
PHASES = {
    'precision': ['确定对象及版本','登记原始资料','统一单位与基准','固定独立检查','参数化建模','导出复测','同机位复核','分级验收'],
    'creative': ['提取创作目标','确定自由度','探索设计方向','锁定比例','制作三维实体','材质与摄影','视觉迭代','按成果验收'],
}


def shot_based(spec):
    # "cinematic" is retained for saved, fingerprinted briefs and older callers.
    return spec.get('goal') in ('visual', 'cinematic')


def named(values, key):
    if not isinstance(values, list) or any(not isinstance(x,str) or not x.strip() for x in values):
        raise ValueError('Expected named '+key)
    return list(dict.fromkeys(x.strip() for x in values))


def new_goal(request, choices):
    """Persist the new intake decision only at creation. Never reinterpret an archived brief."""
    if not isinstance(request,str) or shot_based(choices) or choices.get('goal')=='reference':
        return choices
    branch=choices.get('branch')
    if choices.get('route')=='precision' or branch in ('survey','engineering','replica'):
        return choices
    def stated(pattern):
        return any(not NEGATIVE.search(request[max(0,m.start()-20):m.start()])
                   for m in re.finditer(pattern,request))
    level=choices.get('level')
    film=level=='FILM' or (not level and stated(r'(?<![a-zA-Z])FILM(?![a-zA-Z])|'+FILM_WORDING))
    exact=level in ('L4','L5') or stated(r'L[45]|测绘级|按图纸|尺寸不能有误|严格按尺寸|高保真复原')
    if film and exact:
        return dict(choices,goal='undecided')
    if film and branch not in ('concept','sketch'):
        # A close-up asset grade alone carries no photographic intent. Only
        # keep the old shorthand for an explicitly cinematic reconstruction.
        if not stated(r'(?:电影化|影视级|电影级)(?:的)?(?:历史)?(?:复原|重建|重构)') or choices.get('style'):
            return dict(choices,goal='visual',level='FILM')
        return dict(choices,goal='cinematic')
    if (not choices.get('route') and not exact and not level
            and (branch=='history' or not branch and stated(r'按史料|复原|重建'))):
        return dict(choices,goal='undecided')
    return choices


def interpret(request, choices):
    if not isinstance(request,str) or not request.strip() or not isinstance(choices,dict):
        raise ValueError('Supply the original request and choices')
    if choices.keys() - FIELDS - OPTIONS.keys() - {'focus'}:
        raise ValueError('Unknown production choice')
    route, branch = choices.get('route'), choices.get('branch')
    goal=choices.get('goal')
    if goal not in (None,'visual','cinematic','reference','undecided'):
        raise ValueError('Unknown production goal')
    visual=shot_based(choices)
    directed=goal=='visual'
    if route not in (None,'precision','creative') or (branch is not None and branch not in BRANCHES):
        raise ValueError('Unknown route or branch')
    confirmed = {k:v for k,v in choices.items() if k in OPTIONS or k=='focus'}
    # A cinematic reconstruction is an acceptance goal, not a request for stylized lighting.
    wording=re.sub(FILM_WORDING,'',request) if visual else request
    hints = _signals(wording)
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
    if directed:
        # Let the host resolve style from the conversation, including mixed styles,
        # negation and visual references. Subject names are not rendering instructions.
        hints['style']=[]
    for k, values in hints.items():
        if k in OPTIONS and len(values)==1 and k not in choices:
            confirmed[k]=values[0]
    defaults={}
    if visual:
        if (route=='precision' or branch in ('survey','engineering','replica')
                or (not directed and confirmed.get('level','FILM')!='FILM')
                or confirmed.get('level') in ('L4','L5') or set(hints['level']) & {'L4','L5'}):
            raise ValueError('Keep precision requirements separate from a cinematic version')
        if not branch:
            branch='history' if re.search('历史|史料|旧照|老照片|年代|民国|清代',request) else 'text'
        route='creative'
        if 'view' not in choices and len(hints['view'])>1:
            confirmed['view']=next(k for k in ('orbit','macro','near','normal','far') if k in hints['view'])
        defaults=dict(use='display',priority='quality')
        if not directed:
            defaults['level']='FILM'
        if not directed and not hints['style']:
            defaults['style']='photo'
        for k,v in defaults.items():
            confirmed.setdefault(k,v)
    if not branch:
        explicit = [k for k,(_,label) in BRANCHES.items() if label in request]
        if len(explicit)==1 and (not route or BRANCHES[explicit[0]][0]==route):
            branch=explicit[0]
    if branch and not visual:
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
    if level=='FILM' and route=='precision' and goal!='undecided':
        raise ValueError('Keep the evidence version. Create a separate approved creative FILM branch.')
    if set(products)=={'model'} and quality:
        raise ValueError('Q grades apply to still or video outputs')
    options={**OPTIONS, 'branch':{k:v for k,(r,v) in BRANCHES.items() if not route or r==route},
             'product':PRODUCTS, 'quality':QUALITY, 'direction':{}}
    missing=[] if branch else ['branch']
    missing.extend(k for k in OPTIONS if k not in confirmed)
    if directed:
        options['level']={k:v for k,v in OPTIONS['level'].items() if k not in ('L4','L5')}
        options['level']['FILM']='可供特写的造型细节'
        options['quality']={**QUALITY,'Q4':'高采样与降噪前后复核'}
        if 'style' in missing:
            missing.remove('style')
            missing.insert(0,'style')
    if not products:
        missing.append('product')
    if set(products)-{'model'} and not quality:
        missing.append('quality')
    if confirmed.get('style')=='custom' and not direction.strip():
        missing.append('direction')
    if goal=='undecided':
        missing.insert(0,'goal')
        options['goal']=dict(cinematic='像在现场拍摄，缺失处按年代与构造合理补全',
                             reference='按指定依据核验，列出必须准确的部位与公差')
    selected={k:v for k,v in confirmed.items() if k in OPTIONS}
    basis={k:'explicit' if k in choices else 'wording' for k in selected}
    spec=dict(route=route,branch=branch,products=products,quality=quality,locked=locked,freedom=free,
              direction=direction,reference_policy=policy,phases=PHASES.get(route,[]))
    if visual:
        for k in defaults:
            if k not in choices and not hints[k]:
                basis[k]=goal
        spec.update(goal=goal,phases=['参考与推定','规划最远和最近镜头','分配构件与材质细节',
                                    '白模与接触','实渲与原尺寸审片','修正最明显的失真并复拍','按镜头验收'])
        if directed:
            spec['phases']=['确定画面目标和设计依据','规划镜头和构图','按可见范围分配细节',
                            '预演与剪影','按目标风格出图','同机位修正与复拍','逐镜审查']
    if missing:
        k=missing[0]
        prompt=('这次重建要让观众相信身处现场，还是要按指定资料核验尺寸和形制？'
                if k=='goal' else QUESTIONS[k])
        if visual and k=='view':
            prompt='镜头最近会到哪里？例如隔江看整条街、走到门前，或贴近窗框看石缝。'
        if directed and k=='style':
            prompt='希望观众看到什么样的画面？可以描述观感，也可以指定参考作品。'
        if directed and k=='view':
            prompt='镜头最近能看到哪些细节，是否需要从背面观察？'
        ask=dict(field=k,prompt=prompt,options=options[k])
        return dict(schema=2,request=request,choices=choices,selected=selected,basis=basis,
                    production=spec,questions=[ask['prompt']],next_question=ask,review_required=True,
                    focus=named(confirmed.get('focus',hints['focus']),'focus'),text=ask['prompt'])
    full=_interpret(request,confirmed)
    full.update(schema=2,choices=choices,basis=basis,production=spec,next_question=None)
    if level in ('L4','L5','FILM'):
        full['reconstruction_target']='final'
    full['deliverables']=[PRODUCTS[k] for k in products]
    if directed:
        from .direction import criteria
        target=criteria(full)
        full['film']=dict(scope='按画面目标逐镜验收 · '+target['label']+'。尺寸仅核验单独锁定的项目。',
                          guide='tuligo guide direct',review=spec['phases'])
        full['text']='\n'.join([full['film']['scope'],direction or target['checks'][0],
                              '观察范围 · '+OPTIONS['view'][selected['view']],
                              '交付范围 · '+'、'.join(full['deliverables'])+(' · '+quality if quality else '')])
        return full
    if visual:
        full['film']=dict(scope='电影化重建，按镜头可信度验收。只核验明确锁定的尺寸，不认证历史原貌。',
                          guide='tuligo guide film',review=spec['phases'])
        full['text']='\n'.join([full['film']['scope'],'最近观察距离 · '+OPTIONS['view'][selected['view']],
                               '按依据区分已知、推定与设计。逐镜检查结构、材质、光影和环境。',
                               '交付范围 · '+'、'.join(full['deliverables'])+(' · '+quality if quality else '')])
        return full
    full['text']='\n'.join([BRANCHES[branch][1],*full['text'].splitlines()[:-1],
                           '交付范围 · '+'、'.join(full['deliverables'])+(' · '+quality if quality else '')])
    return full
