"""Offline request interpretation. Explicit choices are authoritative; retain the original wording."""
import json
from pathlib import Path
import re

OPTIONS = {
    'use': dict(display='模型展示', game='游戏场景', research='科研分析', engineering='工程设计',
                product='产品展示', campaign='广告宣传'),
    'view': dict(far='远景', normal='正常观察', near='近距离观察', macro='局部特写', orbit='自由旋转'),
    'level': dict(L1='概念级建模', L2='标准级建模', L3='精细级建模', L4='高保真复原', L5='测绘级建模',
                  FILM='影视级建模'),
    'style': dict(clay='白模', miniature='建筑沙盘', technical='工程展示',
                  realistic='写实效果图', photo='专业摄影', cinema='电影感画面',
                  stylized='风格化写实', cartoon='三维卡通', anime='动漫赛璐璐', painted='手绘',
                  stopmotion='黏土定格', lowpoly='低多边形', custom='自定义'),
    'priority': dict(fast='快速预览', balanced='质量与效率平衡', quality='质量优先'),
}

STANDARD_EN = dict(L1='Concept Modeling', L2='Standard Modeling', L3='Detailed Modeling',
                   L4='High-Fidelity Reconstruction', L5='Survey-Grade Modeling',
                   FILM='Film-Quality Modeling')
# The exact wording of saved briefs participates in revision fingerprints.
_OLD_LEVELS = dict(L1='概念模型', L2='标准模型', L3='精细模型', L4='高仿真复原',
                   L5='测绘级复原', FILM='电影级建模')

DETAIL = {
    'L1': '保留主要体量、轮廓和空间关系，说明概括了哪些部分。',
    'L2': '核对比例、主要构件数量与连接关系，保留识别特征。',
    'L3': '核对可见的构件、开口和接缝，提供重点部位近景。',
    'L4': '按独立资料核准整体和局部，逐项对照可辨认的细节，标出遮挡和推定。',
    'L5': '逐项列出测绘记录、基准和尺寸公差，区分实测与推定。只报告已核验范围。',
    'FILM': '先固定有依据的结构，用多视角概念图补齐设计，再制作经得起特写的真实三维构件。区分已知、推定和美术设计，生成图不作史料。',
}
PRESENTATION = {
    'clay': '用中性单色与柔光展示几何，保留开口和轮廓。',
    'miniature': '以整体比例、底座和场地层次为主，使用沙盘视角。',
    'technical': '展示尺寸、装配和关键剖面，避免遮挡关键关系。',
    'realistic': '核对真实尺度的材质、接地阴影和环境关系。',
    'photo': '检查材质特写、镜头透视、自然曝光与场景尺度。',
    'cinema': '按叙事选择机位和光线，同时保留便于核对的中性视图。',
    'cartoon': '核对夸张比例、清晰层次与柔和的色块。',
    'stylized': '检查真实材质响应与风格化轮廓是否协调。',
    'anime': '核对赛璐璐分色、轮廓线与跨帧稳定性。',
    'painted': '检查笔触方向、色彩层次与跨视角连续性。',
    'stopmotion': '检查手塑痕迹、哑光材质与定格节奏。',
    'lowpoly': '检查剪影、折面节奏与受限配色。',
    'custom': '逐项对照已确认的自定义美术方向。',
}
PATTERNS = {
    'use': dict(game=r'游戏|game\b', research=r'研究|科研|学术|research',
                engineering=r'工程设计|制造|施工|engineering', product=r'产品|商品|product',
                campaign=r'宣传|广告|海报|campaign|commercial', display=r'模型展示|陈列'),
    'view': dict(macro=r'特写|微距|macro', near=r'近距离|近景|拉近|放大看|凑近|走近|close[ -]?up',
                 orbit=r'旋转|交互|环视|360[°度]?|orbit', far=r'远景|远看|鸟瞰|远距离|distant',
                 normal=r'正常观察|人视'),
    'level': dict(L5=r'测绘级|实测级|survey.grade', L4=r'高仿真|高精度|还原|复原|复刻|对照.{0,6}(?:实景|照片|实物)|(?:照片|实景|实物)(?:进行)?对比|按图纸|一比一|1[:：]1|reconstruct|replica',
                  L3=r'精细|精致|细化|精修|细节丰富|detailed',
                  L2=r'标准模型|低模|低面数|low.poly', L1=r'概念(?!图|设计图)|体块|粗模|示意模型|只看体量|concept(?! art)|blockout'),
    'style': dict(clay=r'白模|素模|clay', miniature=r'沙盘|miniature', technical=r'工程展示|工程图|technical',
                  cinema=r'电影(?!级(?:三维)?(?:建模|模型|美术重构))|大片|cinematic', photo=r'照片级|摄影|像照片|实拍|photo(?:real|\b)',
                  realistic=r'写实|逼真|真实感|realistic'),
    'priority': dict(quality=r'质量优先|精度优先|不赶时间|不着急|不惜时间|质量比速度|quality.first',
                     balanced=r'平衡|兼顾|balanced', fast=r'快速|尽快|先看|先出|速度优先|速览|quick|fast'),
}
_NEGATIVE_PREFIX = (r'(?:不需要|不要求|不要|不做|不用|无需|避免|不追求|不必|没必要|别做|不想要|排除|without\b|not\b|no\b)'
                    r'\s*(?:再|做成|做|用|太|像|追求|a |the )?\s*')
NEGATIVE = re.compile(_NEGATIVE_PREFIX+r'(?:测绘级|高仿真|高保真|高精度|照片级)?$', re.I)
_OLD_NEGATIVE = re.compile(_NEGATIVE_PREFIX+r'(?:测绘级|高仿真|高精度|照片级)?$', re.I)
FEATURES = re.compile(r'(?:屋顶|屋面|檐口|瓶身|边缘)?(?:弧度|曲率)|窗户数量|窗列|柱子?间距|柱距|门洞|(?:环形)?石?栏杆|斗拱|彩[画绘]|石雕|倒角|孔位|纹饰|瓶口|圈足|钉头')


def _signals(request, *, legacy=False):
    """Bounded hints only. The host can supply choices for idioms, domain and image context."""
    result = {}
    negative = _OLD_NEGATIVE if legacy else NEGATIVE
    def matches(pattern):
        return [m for m in re.finditer(pattern, request, re.I)
                if not negative.search(request[max(0, m.start()-20):m.start()])]
    for name, options in PATTERNS.items():
        result[name] = [key for key, pattern in options.items() if matches(pattern)]
    codes = list(dict.fromkeys(m[0].upper() for m in matches(r'(?<![a-z0-9])L[1-5](?![a-z0-9])')))
    film = bool(matches(r'电影级(?:三维)?(?:建模|模型|美术重构)|(?-i:(?<![A-Za-z0-9])FILM(?![A-Za-z0-9]))'))
    if not legacy:
        # Exact standard names take precedence over incidental words such as 精细 or 复原.
        named = []
        for key, label in OPTIONS['level'].items():
            short = label.removesuffix('建模').removesuffix('复原')
            english = STANDARD_EN[key].replace('-', '[- ]')
            if matches(short+r'(?!画面|效果|风格)|\b'+english+r'\b'):
                named.append(key)
        if 'FILM' in named:
            film = True
        if not codes:
            codes = [key for key in named if key != 'FILM']
    if codes:
        result['level'] = codes
    if film:
        # Preserve explicit reconstruction goals, even alongside a design request.
        if not codes:
            if matches(r'测绘级|实测级|survey.grade'):
                codes=['L5']
            elif matches(r'高仿真复原|历史原貌|按实物复原'):
                codes=['L4']
        result['level'] = codes+['FILM']
    for view,label in OPTIONS['view'].items():
        if '主要供'+label in request:
            result['view'] = [view]
            break
    labels = matches(r'重点核对[：:\s]*([^。；;\n，,]{1,120})')
    tagged = [v.strip() for m in labels for v in m[1].split('、') if v.strip()]
    result['focus'] = list(dict.fromkeys(tagged or [m[0] for m in matches(FEATURES.pattern)]))
    return result


def _film_brief(view, focus):
    """Host-side art direction. No model invocation or network access here."""
    views = [('front','正面全貌，平视，完整保留顶部和落地边界'),
             ('side','正侧面，展现进深、转折和前后遮挡'),
             ('three_quarter','前侧四分之三视角，核对主体和附属构件的连接')]
    if view == 'orbit':
        views.append(('rear','背面全貌，按正侧面统一开间、厚度与结构连续性'))
    views.append(('detail','局部特写，展示截面、接缝、材质尺度与表面磨损'))
    checks = ['跨视角结构一致性','特写几何与材质','已知、推定与美术设计的区分']
    if view == 'orbit':
        checks.append('侧背面与完整环绕')
    return dict(scope='影视级美术设计一致性，不认证历史原貌或测量精度',
                guide='tuligo guide film', review=checks,
                shots=[dict(id=key, direction=direction) for key,direction in views],
                art_direction='沿用同一主设定图，保持轮廓、构件数量、层高、轴线和材质一致。'
                              '中性光、低畸变，避免遮挡，逐张出图。重点表现'+
                              ('、'.join(focus) or '主体最具辨识度的结构')+'。')


def _interpret(request, choices, *, legacy=False):
    if not isinstance(request, str) or not request.strip():
        raise ValueError('Supply the original nonempty request')
    if not isinstance(choices, dict) or choices.keys() - OPTIONS.keys() - {'focus'}:
        raise ValueError('Invalid intent choices')
    signals = _signals(request, legacy=legacy)
    focus = choices.get('focus', signals['focus'])
    if not isinstance(focus, list) or any(not isinstance(v, str) or not v.strip() for v in focus):
        raise ValueError('Supply a list of named features')
    focus = list(dict.fromkeys(v.strip() for v in focus))
    selected, basis, questions = {}, {}, []
    def select(name, default):
        hints = signals[name]
        value = choices.get(name, hints[0] if hints else default)
        if value not in OPTIONS[name]:
            raise ValueError('Invalid '+name+' choice')
        selected[name] = value
        basis[name] = 'explicit' if name in choices else 'wording' if hints else 'default'
        return value

    use = select('use', 'display')
    view = select('view', 'normal')
    style = select('style', 'technical' if use in ('engineering','research') else 'realistic')
    priority = select('priority', 'balanced')
    low = use == 'game' or view == 'far' or style == 'miniature'
    close = view in ('near','macro') or bool(focus)
    level = select('level', 'L3' if close or not low else 'L2')
    if 'level' not in choices and 'FILM' in signals['level'] and len(signals['level'])>1:
        questions.append('保留原精度，还是另做按概念图验收的电影级模型？' if legacy else
                         '保留原建模标准，还是另做按设计图验收的影视级模型？')
    if 'level' not in choices and not signals['level'] and 'cinema' in signals['style'] and '电影级' in request:
        questions.append('模型要按多视角设计图做电影级建模，还是选 L1 至 L5 的建模精度并采用电影级画面？' if legacy else
                         '你想要经得起特写的影视级建模，还是采用其他建模标准并输出电影感画面？')
    if 'level' not in choices and set(signals['level']) & {'L1','L2'} and set(signals['level']) & {'L4','L5'}:
        questions.append('这次交付要按资料复原，还是只表现体量和主要轮廓？')
    if 'style' not in choices and set(signals['style']) & {'clay','miniature'} and set(signals['style']) & {'photo','cinema','realistic'}:
        questions.append('最终需要单色或沙盘展示、写实成图，还是分别交两版？')
    # A requested render and a reconstruction grade are independent. Never
    # escalate a concept to a surveyed model, or weaken geometry to save time.
    target = 'calibrated' if level in ('L1','L2') else 'detailed'
    if level == 'FILM' or (level in ('L4','L5') and style in ('photo','cinema','realistic')):
        target = 'final'
    deliver = ['模型', '整体预览', '依据与推定范围']
    if level not in ('L1','L2') or close:
        deliver.append('重点局部对照')
    if level in ('L4','L5','FILM'):
        deliver.append('多视角同机位对照')
    if level == 'FILM':
        deliver.extend(['多视角设计图与来源说明','模型特写'])
    if level == 'L5':
        deliver.append('测量来源与误差表')
    if view == 'orbit' or 'orbit' in signals['view'] and 'view' not in choices:
        deliver.append('交互预览')
    if view == 'macro' and level != 'FILM':
        deliver.append('局部特写')
    if style in ('photo','cinema') or level == 'FILM':
        deliver.append('成片与中性核对图')
    order = {'fast':'先交可检查的小样，再按原定标准核验。',
             'balanced':'先验证主形和高风险局部，再完善细节与画面。',
             'quality':'先补齐资料、逐项对照并修正，再提交成品。'}[priority]
    names = {k: OPTIONS[k][v] for k,v in selected.items()}
    if legacy:
        names['level'] = _OLD_LEVELS[level]
        if style == 'cinema':
            names['style'] = '电影级表现'
    summary = ' · '.join(names[k] for k in OPTIONS)
    if focus:
        summary += '\n重点核对'+'、'.join(focus)+'。'
    lines = [summary, DETAIL[level], PRESENTATION[style], order, '交付'+'、'.join(deliver)+'。', *questions]
    result = dict(schema=1, request=request, choices=choices, selected=selected, basis=basis, focus=focus,
                  deliverables=deliver, reconstruction_target=target, questions=questions,
                  review_required=bool(questions), text='\n'.join(lines))
    if level == 'FILM':
        result['film'] = _film_brief(view, focus)
        if legacy:
            result['film']['scope'] = '电影级美术设计一致性，不认证历史原貌或测量精度'
    return result


def resolve(request=None, *, from_file=None, output=None, production=False, **overrides):
    if from_file is not None:
        if request is not None:
            raise ValueError('Supply one intent source')
        existing = load(from_file)
        request, choices = existing['request'], existing['choices'].copy()
    else:
        choices = {}
    changes = {k:v for k,v in overrides.items() if v is not None}
    choices.update(changes)
    if (production or choices.keys() - OPTIONS.keys() - {'focus'} or
            (from_file is not None and existing['schema'] == 2)):
        from .routing import interpret, new_goal
        if from_file is None or ('level' in changes and existing.get('next_question')):
            choices = new_goal(request, choices)
        if (choices.get('goal')=='undecided' and from_file is not None and
                (changes.get('branch') in ('engineering','survey','replica') or changes.get('level') in ('L4','L5'))):
            choices['goal']='reference'
        result = interpret(request, choices)
    else:
        result = _interpret(request, choices)
    if from_file is not None and not changes and not production and result['selected'] != existing['selected']:
        # New aliases must not silently reinterpret a previously saved selection.
        result = existing
    if output:
        with Path(output).open('x', encoding='utf8') as f:
            json.dump(result, f, ensure_ascii=False, indent=2)
    return result


def load(value):
    data = value if isinstance(value,dict) else json.loads(Path(value).read_bytes())
    if isinstance(data,dict) and data.get('schema') == 2:
        from .routing import interpret
        resolved = interpret(data['request'], data['choices'])
        if data != resolved:
            raise ValueError('Production brief changed. Regenerate from the confirmed choices.')
        return resolved
    if not isinstance(data,dict) or data.get('schema') != 1:
        raise ValueError('Use an existing intent JSON or record the conversation with intent --output')
    resolved = _interpret(data['request'], data['choices'])
    if data != resolved and set(data) != {'schema','request','choices'}:
        previous = _interpret(data['request'], data['choices'], legacy=True)
        if data == previous:
            return previous
        raise ValueError('Regenerate the brief from request and choices. Derived fields changed.')
    return resolved
