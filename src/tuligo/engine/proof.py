"""Tuligo. Assemble, verify, trace, develop, review and publish independent series."""
from pathlib import Path
import argparse
import copy
import json
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import uuid

from tuligo.engine import aec_release
from tuligo.engine import delivery
from tuligo.engine import engineering
from tuligo.engine import revisions
from tuligo.engine.delivery import check_files, snapshot, write
from tuligo.engine.studio import read, digest, signature

S = Path(__file__).resolve().parent
RT = S/'runtime'


def validate_review(policy):
    if not isinstance(policy, dict):
        raise ValueError('Review must be an object')
    for name, rect in policy.get('regions', {}).items():
        x0, y0, x1, y1 = rect
        if name in ('frame','width','height') or not (0<=x0<x1<=1 and 0<=y0<y1<=1):
            raise ValueError('Invalid measurement region '+name)
    if 'spots' in policy:
        spots = policy['spots']
        if len(spots)!=4 or any(not (0<=x<=1 and 0<=y<=1) for x,y in spots):
            raise ValueError('Expected four normalized detail centers')
    for rule in policy.get('controls', []):
        lo, hi = rule['range']
        lower, upper = rule['bounds']
        values = [lo, hi, lower, upper, rule['gain'], rule['step'], rule.get('weight',1)]
        if (not all(math.isfinite(v) for v in values) or lo>=hi or lower>upper or
                rule['step']<0 or rule.get('weight',1)<0):
            raise ValueError('Invalid score control')
    return policy


def controls(art, policy):
    if policy.get('controls'):
        return policy['controls']
    art.setdefault('exposure',1.14)
    return [dict(metric='frame.clipped',range=[0,.012],control='exposure',
                 gain=-2.4,step=.14,bounds=[.3,2.4])]


def verify_frame(prefix, timing, stats, args):
    # proofs has already decoded the PNG. Independently check its format and
    # dimensions against the measured image and verify both preview writes.
    with prefix.with_suffix('.png').open('rb') as f:
        header=f.read(26)
    if (header[:8]!=b'\x89PNG\r\n\x1a\n' or header[12:16]!=b'IHDR'
            or header[24:]!=bytes((16,2))
            or struct.unpack('>II',header[16:24])!=(stats['width'],stats['height'])
            or timing['width']!=args.width or timing['spp']!=args.spp):
        raise ValueError('Unexpected PNG or render parameters: '+prefix.name)
    for suffix in ('-view.jpg','-details.jpg'):
        with prefix.with_name(prefix.name+suffix).open('rb') as f:
            f.seek(-2,2)
            if f.read()!=b'\xff\xd9':
                raise ValueError('Truncated preview: '+prefix.name+suffix)


def limit(x,a,b):return min(b,max(a,x))
def resolve(p,parts):
    for k in parts:p=p[k]
    return p
def feedback(art,stats,targets):
    next_art=copy.deepcopy(art);moves=[];loss=0.
    for goal in targets:
        value=resolve(stats,goal['metric'].split('.'));lo,hi=goal['range']
        gain=goal['gain'];current=resolve(art,goal['control'].split('.'))
        if not math.isfinite(value) or lo>=hi:raise ValueError('Invalid quality measurement')
        delta=limit(value,lo,hi)-value
        loss+=goal.get('weight',1)*abs(delta)/(hi-lo)
        if not delta:continue
        key=goal['control'].split('.');parent=resolve(next_art,key[:-1])
        new=round(limit(current+limit(gain*delta,-goal['step'],goal['step']),*goal['bounds']),7)
        if new==current:continue
        parent[key[-1]]=new
        moves.append(dict(metric=goal['metric'],observed=value,control=goal['control'],before=current,after=new))
    return next_art,round(loss,5),moves

def options(argv=None):
    ap=argparse.ArgumentParser(prog='tuligo render',description='For direct path tracing use tuligo trace input.glb new_project. For a raster draft use tuligo preview input.glb output.png. For project tracing: tuligo render P --series look --width 1280 --spp 16 --rounds 1.')
    ap.add_argument('project',type=Path)
    ap.add_argument('--series',default='look')
    ap.add_argument('--rounds',type=int,default=3)
    ap.add_argument('--width',type=int,default=3840)
    ap.add_argument('--spp',type=int,default=96)
    ap.add_argument('--seed',type=Path)
    ap.add_argument('--inputs',type=Path,help='Sculta module set and geometry reference')
    ap.add_argument('--sources',type=Path,help='Check original files against the sealed contract')
    ap.add_argument('--rebuild',action='store_true')
    ap.add_argument('--audit',action='store_true')
    ap.add_argument('--audit-only',action='store_true',help='Stop after GLB verification, without a render')
    ap.add_argument('--trace-reference',action='store_true',help='Original single-sample raygen')
    ap.add_argument('--check-build',action='store_true')
    ap.add_argument('--variants',nargs='+',type=Path,help='Additional full art files')
    ap.add_argument('--reuse-scene',action='store_true')
    ap.add_argument('--linear-mib',type=int,default=320,help='Last linear frame retention budget, zero disables it')
    ap.add_argument('--full-recompute',action='store_true',help='Disable scene, linear and audit reuse')
    ap.add_argument('--record-proof',action='store_true')
    ap.add_argument('--reuse-from',help='Verify a completed single proof, otherwise render')
    ap.add_argument('--rescore-from',help='Re-evaluate a verified proof without running ray tracing')
    ap.add_argument('--policy',type=Path,help='Replacement review JSON for --rescore-from')
    args=ap.parse_args(argv)
    args.project=args.project.resolve(strict=True)
    for name in (args.series,args.reuse_from,args.rescore_from):
        if name is not None:
            delivery.label_name(name)
    if args.rounds<1 or args.width<64 or args.spp<1 or args.linear_mib<0:
        ap.error('Invalid render budget')
    if args.policy and not args.rescore_from:
        ap.error('--policy requires --rescore-from')
    if args.rescore_from and any((args.audit_only,args.rebuild,args.sources,args.audit,
            args.seed,args.variants,args.reuse_from,args.full_recompute,args.record_proof,
            args.reuse_scene,args.inputs,args.trace_reference)):
        ap.error('Re-review accepts a source series and a policy, no new render inputs')
    if args.audit_only and any((args.variants,args.reuse_from,args.record_proof,args.reuse_scene)):
        ap.error('Audit only cannot produce an image')
    if args.reuse_from and (args.variants or args.rebuild or args.full_recompute):
        ap.error('Cannot combine redelivery with a new render or rebuild')
    if (args.variants or args.record_proof or args.reuse_from) and args.rounds!=1:
        ap.error('Variants and redelivery require --rounds 1')
    if args.sources:
        args.sources=args.sources.resolve(strict=True)
    if args.inputs:
        args.inputs=args.inputs.resolve(strict=True)
    args.audit=bool(args.audit or args.audit_only or args.sources or
                    (args.rebuild and any((args.project/p).exists() for p in ['contract.lock.json','checks.json'])))
    return args


def environment(args):
    env=os.environ.copy()
    for key in ('PLANT','PREVIEW','GUIDES','AEC_MODEL','AEC_ART','EXPOSURE','AEC_PBR','AEC_TRACE_REFERENCE'):
        env.pop(key,None)
    if args.trace_reference:
        env['AEC_TRACE_REFERENCE']='1'
    env.update(AEC_LIBRARY=str(S.parent), AEC_RUNTIME=str(RT), PREVIEW='1',
               TULIGO_LINEAR_MIB=str(args.linear_mib))
    env.setdefault('CARGO_TARGET_DIR',str(aec_release.default_target()))
    env.setdefault('CARGO_BUILD_JOBS','1')
    return env


def assets(root, spec, art, exe):
    from tuligo.engine.shelf import Shelf
    shelf=Shelf(*(root/p for p in spec.get('catalogs',[])))
    paths=[]
    if spec.get('context'):
        context=root/spec['context']
        paths.append(context)
        paths.extend(context.parent/m['file'] for m in read(context).get('meshes',[]))
    lock=root/'assets.lock.json'
    if lock.exists():
        paths.append(lock)
        for key, expected in read(lock).items():
            if expected!=shelf.items.get(key,(None,None))[0]:
                raise ValueError('Changed or missing locked asset '+key)
            shelf.load(key)
    if 'field_sky' in art:shelf.load('sky.'+art.get('field_env','ballawley_park')+'@1','data')
    if 'specimens' in art:shelf.load('field.botany@1','collection')
    bindings={}
    for slot,params in (art.get('pbr') or {}).items():
        key=params['asset']
        if key=='glb:uv0':
            # The source bytes are in the fingerprinted Plant.glb. No external URI resolution.
            if set(params)-{'asset','gain','tint','metallic_mul','roughness_mul','normal_scale'}:
                raise ValueError('Embedded UV0 bindings accept material factors only')
            bindings[slot]={'asset':key}
            continue
        base=shelf.load(key,'material')
        info=shelf.items[key][0]
        channels=info['channels']
        if set(channels)!={'normal','metallic','roughness'} or info['normal_format']!='OpenGL':
            raise ValueError('Expected OpenGL normal and metallic-roughness maps for '+key)
        bindings[slot]={'asset':key,'tile_m':info['tile_m'],'basecolor':str(base),
                        **{ch:str(shelf.load(ref,'texture')) for ch,ref in channels.items()}}
    deps=revisions.dependencies(shelf,spec,root,exe)
    return shelf,bindings,{**snapshot(paths),**{str(p):v for p,v in deps.items()}}


def rejudge(args, stage, env):
    root, source, label = args.project, args.rescore_from, args.series
    data=delivery.verified(root,source)
    before=read(root/'rounds'/(source+'-summary.json'))
    tag=before['rank_by_bands']
    if tag+'.png' not in data['files']:
        raise ValueError('Selected frame is not in this receipt')
    old=root/'rounds'/tag
    art=read(old.with_name(tag+'-art.json'))
    rule_path=root/(args.policy or 'review.json')
    policy=validate_review(read(rule_path))
    action=delivery.review_action(data['nodes'],policy)
    write(stage/(label+'-review.json'),policy)
    if action=='remeasure':
        # proofs reads review.json from its cwd. The original project remains untouched.
        program=aec_release.ensure(RT,env,args.check_build)
        exe=aec_release.executable(*program,'proofs')
        if digest(exe)!=data['inputs'].get(str(exe)):
            raise ValueError('Measurement program changed')
        with tempfile.TemporaryDirectory(dir=stage) as t:
            write(Path(t)/'review.json',policy)
            subprocess.run([exe,str(old)+'.png',stage/label],cwd=t,env=env,check=True)
        stats=read(stage/(label+'-quality.json'))
    else:
        stats=read(old.with_name(tag+'-quality.json'))
    _,loss,moves=feedback(art,stats,controls(art,policy))
    original=next(r for r in before['history'] if r['tag']==tag)
    decision=dict(action=action,source=source,frame=tag,new_image=False,
                  old_band_error=original['band_error'],band_error=loss,
                  next_changes=moves,visual_review_required=True)
    if read(rule_path)!=policy or delivery.verified(root,source)!=data:
        raise RuntimeError('Source or policy changed during review')
    write(stage/(label+'-summary.json'),decision)
    delivery.publish(root,stage,label,dict(kind='review',source=source,
                     source_hash=signature(data),nodes=delivery.policy_nodes(policy)))
    print(json.dumps(decision,ensure_ascii=False))


def render(args, root, stage, label, art, policy, env, frames, program, nodes,
           post_keys, files, locked, pending):
    targets=controls(art,policy)
    best=math.inf
    champion=None
    best_art=art
    plateau=0
    history=[]
    routes=[]
    stop='round_limit'
    for i in range(args.rounds):
        tag=label+str(i+1)
        prefix=stage/tag
        def file(suffix):
            return stage/(tag+suffix)
        write(file('-art.json'),art)
        env['AEC_ART']=str(file('-art.json'))
        volatile=snapshot([file('-art.json')])
        if env.get('AEC_PBR'):
            volatile.update(snapshot([Path(env['AEC_PBR'])]))
        check_files(files)
        start=time.monotonic()
        try:
            with file('.log').open('x',encoding='utf8') as log:
                frames.render([aec_release.executable(*program,'waterframe'),str(args.width),
                              str(args.spp),str(prefix)],root,env,log,nodes['scene'])
        except (OSError,RuntimeError,subprocess.SubprocessError):
            diagnostic=root/'cache'/f'failed-{tag}-{uuid.uuid4().hex[:8]}.log'
            if file('.log').is_file():
                shutil.copyfile(file('.log'),diagnostic)
                print('Renderer failed. See',diagnostic,file=sys.stderr)
            raise
        seconds=round(time.monotonic()-start,4)
        timing=read(file('.json'))
        route=delivery.art_nodes(nodes['scene'],art,post_keys)
        if timing['retone'] and frames.last_trace!=route['trace']:
            raise RuntimeError('Inconsistent linear replay')
        frames.last_trace=route['trace']
        routes.append(dict(tag=tag,retone=timing['retone'],**route))
        check_files(volatile)
        check_files(files)
        subprocess.run([aec_release.executable(*program,'proofs'),file('.png'),prefix],
                       cwd=root,env=env,check=True)
        check_files(volatile)
        check_files(files)
        stats=read(file('-quality.json'))
        verify_frame(prefix,timing,stats,args)
        candidate,loss,moves=feedback(art,stats,targets)

        if loss<best:
            best=loss;champion=tag;best_art=art;plateau=0
        else:
            plateau+=1
            candidate=copy.deepcopy(best_art);moves=[]
            for key in sorted({g['control'] for g in targets}):
                parts=key.split('.')
                cur,prev=resolve(art,parts),resolve(best_art,parts)
                if cur!=prev:
                    mid=round((cur+prev)*.5,8)
                    resolve(candidate,parts[:-1])[parts[-1]]=mid
                    moves.append(dict(control=key,before=cur,after=mid,reason='backtrack'))
        row=dict(tag=tag,render_s=seconds,including_review_s=round(time.monotonic()-start,3),band_error=loss,next_changes=moves)
        history.append(row);print(json.dumps(row,ensure_ascii=False),flush=True)
        if loss==0:stop='within_bands';break
        if plateau>=2:stop='plateau';break
        if not moves:stop='no_bounded_change';break
        art=candidate
    write(stage/(label+'-summary.json'),dict(lock=locked,history=history,
          rank_by_bands=champion,stop=stop,visual_review_required=True,
          engineering_review=pending,execution=routes))
    return routes


def run_series(args, label, seed, frames, memo, program, post_keys, gpu, stage, env, fixed):
    root=args.project
    if args.rescore_from:
        rejudge(args,stage,env)
        return
    spec=read(root/'shot.json') if (root/'shot.json').is_file() else {}
    if not spec and not args.audit_only:
        raise ValueError('Missing shot.json')
    # Rebuild applies only to the initial series. The new GLB is independently usable.
    if args.full_recompute:
        memo.clear()
    inputs, model, audit_key, pending=engineering.prepare(
        root,spec,args,env,program,stage,label,memo)
    if args.audit_only:
        write(stage/(label+'-summary.json'),dict(model=model,engineering_review=pending,new_image=False))
        delivery.publish(root,stage,label,dict(kind='audit',inputs=inputs,
                         nodes=dict(model=model,audit=audit_key)))
        return
    art_file=root/(seed or 'art.json')
    art=read(art_file)
    policy=validate_review(read_optional(root/'review.json'))
    controls(art,policy)
    shelf,bindings,assets_used=assets(root,spec,art,program[0])
    inputs.update(assets_used)
    for path,expected in inputs.items():
        if fixed.setdefault(path,expected)!=expected:
            raise ValueError('Batch input changed: '+path)
    # Only actual scene files affect the renderer session. Audit evidence has its own key.
    scene_inputs=dict(assets_used)
    scene_inputs[str(root/'shot.json')]=inputs[str(root/'shot.json')]
    nodes=delivery.graph(args,scene_inputs,model,audit_key,bindings,gpu,art,policy,post_keys)
    nodes['delivery']=signature([nodes['delivery'],inputs])
    base=inputs | {str(art_file):fixed[str(art_file)]}
    if args.reuse_from and delivery.lookup(root,args.reuse_from,nodes,gpu):
        check_files(fixed)
        check_files(inputs)
        return args.reuse_from
    if args.reuse_from:
        print('Delivery miss. Recomputing from model.',file=sys.stderr)
    if delivery.receipt(root,label).exists() or (root/'rounds'/(label+'-summary.json')).exists():
        raise FileExistsError('Use a new series label')
    locked={str(Path(p).relative_to(root)):fp for p,fp in inputs.items()
            if Path(p).is_relative_to(root) and Path(p).name not in ('source.json',)}
    if policy:
        write(stage/(label+'-review.json'),policy)
        locked['review.json']=fixed[str(root/'review.json')]
    if bindings:
        runtime=stage/(label+'-bindings.json')
        write(runtime,bindings)
        env['AEC_PBR']=str(runtime)
        locked[str(Path('rounds')/runtime.name)]=digest(runtime)
        shelf.lock(stage/(label+'-assets.lock.json'))
    routes=render(args,root,stage,label,art,policy,env,frames,program,nodes,post_keys,
                  inputs|fixed,locked,pending)
    if read_optional(root/'review.json')!=policy:
        raise RuntimeError('Review policy changed')
    delivery.publish(root,stage,label,dict(kind='render',nodes=nodes,inputs=base,
        repeatable=bool(gpu and args.rounds==1 and (args.record_proof or args.variants or args.reuse_from)),
        routes=routes,post_keys=post_keys,gpu=gpu,engineering_review=pending,
        budget=dict(width=args.width,spp=args.spp,reference=args.trace_reference)))


def read_optional(path):
    return read(path) if path.is_file() else {}


class Runtime:
    """Cache validated tool discovery only within one job, never scene data."""
    def __init__(self, offline=False):
        self.offline=offline
        self.program=None
        self.gpu=None
        self.device_checked=False

    def prepare(self,env,check_build,device=True):
        if device and not self.device_checked:
            self.gpu=revisions.device()
            self.device_checked=True
            if not self.gpu:
                print('Device not identified. Cross-process redelivery disabled.',file=sys.stderr)
        if self.program is None or check_build:
            program=aec_release.ensure(RT,env,check_build)
            self.post_keys=json.loads(subprocess.check_output(
                [aec_release.executable(*program,'waterframe'),'--post-fields'],env=env))
            self.program=program
        return self.program,self.post_keys,self.gpu


def execute(args,runtime=None):
    runtime=runtime or Runtime()
    root=args.project
    (root/'cache').mkdir(exist_ok=True)
    (root/'rounds').mkdir(exist_ok=True)
    env=environment(args)
    if runtime.offline:
        env.update(CARGO_NET_OFFLINE='true',CARGO_BUILD_JOBS='1',CARGO_PROFILE_RELEASE_DEBUG='0')
    program=None
    post_keys=[]
    gpu=None
    paths=[]
    if not (args.rescore_from or args.audit_only):
        paths=[root/(p or 'art.json') for p in [args.seed,*(args.variants or [])]]
        paths.extend(root/f for f in ('shot.json','review.json','Plant.glb','assets.lock.json',
                      'checks.json','contract.lock.json') if (root/f).is_file())
    fixed=snapshot(paths)
    if args.rebuild or not (args.rescore_from or args.audit_only):
        program,post_keys,gpu=runtime.prepare(env,args.check_build,device=bool(paths))
    frames=revisions.Frames(bool((args.variants or args.reuse_scene) and not args.full_recompute))
    memo={}
    results=[]
    try:
        for i,seed in enumerate([args.seed,*(args.variants or [])]):
            start=time.monotonic()
            name=args.series if i==0 else f'{args.series}_{i+1}'
            with tempfile.TemporaryDirectory(prefix='.tuligo-',dir=root/'cache') as tmp:
                results.append(run_series(args,name,seed,frames,memo,program,post_keys,gpu,Path(tmp),env.copy(),fixed))
            if args.variants:
                print(json.dumps(dict(variant=name,elapsed_s=time.monotonic()-start)),flush=True)
            args.rebuild=False
            if paths and str(root/'Plant.glb') not in fixed:
                fixed[str(root/'Plant.glb')]=digest(root/'Plant.glb')
    finally:
        frames.close()
    return results


def main():
    execute(options())


if __name__=='__main__':
    main()
