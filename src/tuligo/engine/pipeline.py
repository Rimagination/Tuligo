"""Compile a confirmed brief to named production stages. No model calls or approval here."""
from pathlib import Path
import math
import shutil

from .camera import read
from .intent import load
from .quality import fingerprint
from .routing import shot_based
from .. import __version__

INTEGRATIONS=Path(__file__).parent/'runtime/src/integrations'
NATIVE={'template','forge'}
BUILDERS={'template':'forge','forge':'forge','assembly':'assembly','scene':'glb',
          'master':'master','sculta':'sculta'}


def providers():
    data=read(INTEGRATIONS/'integrations.json')
    for v in data.values():
        if v['kind']=='native':
            v['sha256']=fingerprint(INTEGRATIONS/v['module'])
            v['notice_sha256']=fingerprint(INTEGRATIONS/v['notice'])
    return data


def pipeline(plan=None, folder=None, *, intent=None, previous=None, master=None, verify=False,
             gpu_mesh=False, sobol=False, oidn_shared=None, adaptive_min=None):
    """No arguments lists capabilities. An intent asks one question. A plan runs preflight or build."""
    from .production import produce
    if ((not plan and any((folder,previous,master,verify,gpu_mesh,sobol,oidn_shared,adaptive_min is not None)))
            or (intent and plan) or (verify and not folder)):
        raise ValueError('Use --intent alone or PLAN [NEW] [--previous PARENT] [--verify with NEW]')
    if not intent and not plan:
        from .shelf import Shelf
        tools=providers()
        tools['sculta']['available']=bool(shutil.which('sculta'))
        tools['materialcraft']['assets']=sorted(k for k,(v,_) in Shelf().items.items()
                if k.startswith('mat.mc.') and v['kind']=='material')
        from .organic import KINDS
        return dict(schema=1,version=__version__,builders=sorted(BUILDERS),providers=tools,
                    organic=dict(builder='assembly',kinds=list(KINDS),guide='tuligo guide organic',
                                 fusion='fusion.parts, cell_m, radius_m, joints, tint',
                                 softbody='tuligo softbody PLAN NEW --json',
                                 subsurface='trace --art ART (subsurface by material, guide render)',
                                 fit='tuligo organic PLAN NEW --render --json'),
                    stages=['intent','model','inspect','surfaces','motion','still','video','review'],
                    delivery_allowed=False)
    if plan:
        path=Path(plan).resolve(strict=True)
        doc=read(path)
        intent=path.parent/doc['intent']
    brief=load(intent)
    if brief['schema']!=2:
        raise ValueError('Use intent --production for new projects')
    if brief['review_required'] or not plan:
        return dict(stage='question' if brief['review_required'] else 'plan',next_question=brief['next_question'],
                    production=brief['production'],selected=brief['selected'],delivery_allowed=False,
                    review_required=brief['review_required'])
    if (shot_based(brief['production']) and not folder and not BUILDERS.keys() & doc.keys()
            and not any((previous,master,gpu_mesh,sobol,oidn_shared,adaptive_min is not None))):
        from .film_scene import preview_plan
        return preview_plan(doc,brief)
    return produce(plan,folder,check=not folder,previous=previous,master=master,verify=verify,
                   gpu_mesh=gpu_mesh,sobol=sobol,oidn_shared=oidn_shared,adaptive_min=adaptive_min)


def bind_modifiers(record, overrides):
    """Expand named overrides once, before native incremental geometry keys are computed."""
    mode=record['mode']
    if overrides is not None and (mode not in NATIVE or not isinstance(overrides,dict) or not overrides):
        raise ValueError('Modifiers need named forge or template parts')
    if mode not in NATIVE:
        return {}
    parts=record['recipe']['parts']
    for key,stack in (overrides or {}).items():
        if key not in parts or 'modifiers' in parts[key]:
            raise ValueError('Unknown or duplicate modifier target: '+key)
        parts[key]['modifiers']=stack
    stacks={k:v['modifiers'] for k,v in parts.items() if 'modifiers' in v}
    if not stacks:
        return {}
    from .forge import compile_native
    return compile_native(stacks=stacks)['stacks']


def surface_inputs(record, media):
    doc=record['plan']
    if 'surfaces' not in doc:
        return {}
    bindings=doc['surfaces']
    if not isinstance(bindings,dict) or not bindings:
        raise ValueError('Use a named MaterialCraft surface map')
    if not media or any(item['backend']!='trace' for item in media.values()):
        raise ValueError('MaterialCraft surface bindings require trace on each requested image or video')
    from .shelf import Shelf
    shelf=Shelf()
    inputs=record['inputs']['files']
    art=read(inputs['file.art']['path']) if 'file.art' in inputs else {}
    known=record['recipe']['materials'] if record['mode'] in NATIVE else None
    for slot,spec in bindings.items():
        if not slot.strip() or known is not None and slot not in known:
            raise ValueError('Unknown material slot: '+slot)
        if slot in art.get('pbr',{}) or slot in art.get('aliases',{}):
            raise ValueError('Conflicting material mapping in art: '+slot)
        if not isinstance(spec,dict) or set(spec)-{'asset','tile_m','gain','normal_scale','roughness_mul','metallic_mul'}:
            raise ValueError('Invalid surface options for '+slot)
        key=spec.get('asset')
        if not isinstance(key,str) or not key.startswith('mat.mc.') or key not in shelf.items:
            raise ValueError('Unknown MaterialCraft asset for '+slot)
        for name,value in spec.items():
            if name!='asset' and (type(value) not in (int,float) or not math.isfinite(value)
                    or value<0 or name=='tile_m' and value==0):
                raise ValueError('Invalid '+name+' for '+slot)
        shelf.load(key,'material')
        for ref in shelf.used[key]['channels'].values():
            shelf.load(ref,'texture')
    for ref,info in shelf.used.items():
        inputs['file.mc.'+ref]=dict(path=str(shelf.items[ref][1]),sha256=info['sha256'])
    return shelf.used


def compile_graph(record, media, modifiers):
    ops=bind_modifiers(record,modifiers)
    assets=surface_inputs(record,media)
    sources=providers()
    owner={op:key for key,v in sources.items() for op in v['ops']}
    used={owner[name] for stack in ops.values() for name in stack}
    builder=BUILDERS[record['mode']]
    if builder=='sculta':
        used.add('sculta')
    brief=record['intent']
    doc=record['plan']
    spec=brief['production']
    steps=[]
    def add(key,requires,**settings):
        steps.append(dict(id=key,requires=requires,**settings))
    add('intent',[],route=spec['route'],branch=spec['branch'],level=brief['selected']['level'],
        quality=spec['quality'],style=brief['selected']['style'],products=spec['products'])
    named={}
    if record['mode'] in NATIVE:
        named['parts']=sorted(record['recipe']['parts'])
        named['materials']=sorted(record['recipe']['materials'])
    if builder=='assembly':
        from .organic import KINDS, required_links
        recipe=record['recipe']
        if any(p['kind'] in KINDS for p in recipe['parts']):
            named['parts']=[p['name'] for p in recipe['parts']]
            if 'fusion' in recipe:
                named['fusion']=recipe['fusion']
            named['contacts']=[list(pair) for pair in required_links(recipe)]
    if builder=='sculta':
        named['executable']=record['recipe']['tool']
    add('model',['intent'],builder=builder,modifiers=ops,providers=sorted(used),**named)
    add('inspect',['model'],checks=sorted(doc.get('checks',{})))
    dependencies=['inspect']
    if assets:
        used.add('materialcraft')
        add('surfaces',['inspect'],bindings=doc['surfaces'],provider='materialcraft')
        dependencies=['surfaces']
    for kind,opts in media.items():
        needs=dependencies.copy()
        if kind=='video':
            keys=doc[kind]['keyframes']
            segments=[k['frame'] for k in keys if isinstance(k.get('curve'),dict)]
            if segments:
                used.add('vork')
            add('motion',['intent'],eased_segments=segments,frames=len(opts['frames']),fps=doc[kind]['fps'])
            needs.append('motion')
        add(kind,needs,backend=opts['backend'],width=opts['width'],height=opts['height'],
            spp=opts['spp'] if opts['backend']=='trace' else 1)
    add('review',['inspect',*media],automatic_approval=False)
    return dict(schema=1,stages=steps,providers={
        k:{field:v for field,v in sources[k].items() if field!='examples'} for k in sorted(used)
    },assets=assets)


def configure_trace(graph, options):
    """Attach the exact sources requested for trace stages, independent of the actual execution receipt."""
    steps=[s for s in graph['stages'] if s.get('backend')=='trace']
    names=['pbrt_sobol'] if options['sobol'] else []
    if options['oidn_sha256']:
        names.extend(['vork_oidn','pbrt_filter'])
    if not steps and (names or options['adaptive_min'] is not None):
        raise ValueError('Sampling and denoising require a trace still or video')
    sources=providers()
    for name in names:
        graph['providers'][name]={k:v for k,v in sources[name].items() if k!='examples'}
    for step in steps:
        step['providers']=names
    graph['accelerators']=options


def receipt(record):
    """Record actual stage outcomes separately from the requested work and the independent review."""
    media=record['media']
    files=record['files']
    outcome=dict(intent=dict(state='confirmed',sha256=files['intent.json']),
                 model=dict(state='built',sha256=files['model.glb'],build=record['build']),
                 inspect=dict(state='checked',report=files['inspection.json'],quality=files['quality.json']),
                 review=dict(state='blocked' if record['blockers'] else 'pending'))
    for item in record['pipeline']['stages']:
        name=item['id']
        if name=='surfaces':
            outcome[name]=dict(state='bound' if media else 'skipped',sha256=files['art.json'])
        if name=='motion':
            outcome[name]=dict(state='sampled' if 'video' in media else 'skipped')
        if name in ('still','video') or name.startswith('film-'):
            if name in media:
                result=media[name]
                outcome[name]=dict(state='built',sha256=result['sha256'],frames=result['frames'],
                                   reused_frames=result['reused_frames'])
                if 'reused_from' in result:
                    outcome[name].update(state='reused',reused_from=result['reused_from'])
                if 'execution' in result:
                    outcome[name]['execution']=result['execution']
                if 'resident_frames' in result:
                    outcome[name]['resident_frames']=result['resident_frames']
            else:
                outcome[name]=dict(state='skipped')
    return dict(version=record['version'],pipeline=record['pipeline'],outcome=outcome,
                plan_sha256=files['plan.json'],blockers=record['blockers'],delivery_allowed=False)
