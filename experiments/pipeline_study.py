"""Local dev.6 integration study. Only engineering checks, never a visual delivery."""
from argparse import ArgumentParser
from pathlib import Path
import json
import statistics
import time

from tuligo import api, __version__
from tuligo.engine.camera import save, read
from tuligo.engine.production import _link
from tuligo.engine.quality import fingerprint


def start(root,subject,branch,products):
    root.mkdir()
    brief=api.intent('Tuligo development fixture '+subject,output=root/'intent.json',
                     branch=branch,view='normal',use='display',level='L3',style='photo',
                     priority='quality',product=products,quality='Q1')
    if brief['review_required']:
        raise ValueError(brief['next_question'])


def run(root,label,doc,parent=None):
    plan=root/(label+'.json')
    save(plan,doc)
    preflight=api.pipeline(plan,previous=parent)
    if preflight['blockers']:
        raise RuntimeError(preflight['blockers'])
    revision=root/label
    output=api.pipeline(plan,revision,previous=parent,verify=True)
    if output['delivery_allowed'] or output['blockers']:
        raise RuntimeError(output['blockers'])
    record=_link(revision)['record']
    if not record['build']['verified'] or record['pipeline']!=preflight['pipeline']:
        raise RuntimeError('Build differs from planned operation')
    evidence=read(revision/'pipeline.json')
    return dict(providers=sorted(record['pipeline']['providers']),outputs=evidence['outcome'],
                measured=record['measurements']['results'],changed=record['measurements'].get('changed_nodes'),
                asset_files=len(record['pipeline']['assets']),stage=output['stage'])


def footing(root):
    start(root,'footing','engineering',['model','still'])
    (root/'block.sculta').write_text(
        'Footing = box(@{length},@{width},@{height},z0=0) | mat("Concrete",color=(0.55,0.55,0.55))'+'\n',
        encoding='utf8')
    dims=dict(length=2000,width=1000,height=600)
    doc=dict(intent='intent.json',sculta='block.sculta',datum='m, Z up, base centre',
             sources={'design':dict(origin='design',note='Synthetic test dimensions in millimetres')},
             parameters={k:dict(value=v,unit='mm',source='design') for k,v in dims.items()},
             checks={k:dict(span=['Footing'],axis=a,target=k,tolerance=.0001,source='design')
                     for k,a in zip(dims,'xyz')},
             surfaces={'Concrete':{'asset':'mat.mc.cast@1','tile_m':3.2,'normal_scale':.6}},
             still=dict(width=448,height=280,spp=4,renderer='trace'))
    return run(root,'v1',doc)


def planter(root):
    start(root,'planter','text',['model','video'])
    doc=api.produce(example='planter')
    doc['modifiers']={'Pot':[dict(op='bulge',center_m=[0,0,.1025],span_m='@height',strength=.038),
                             dict(op='dab',center_m=[.107,0,.145],radius_m=.048,offset_m=[-.004,0,0],
                                  falloff=[[0,1],[.45,.65],[1,0]])]}
    doc['video']=dict(width=352,height=220,spp=4,renderer='trace',fps=12,
                      keyframes=[dict(frame=0,azimuth=-75,curve={'ease':[.82,.15]}),
                                 dict(frame=6,azimuth=-15,curve='smooth'),dict(frame=11,azimuth=35)])
    a=run(root,'v1',doc)
    doc['video']['keyframes'][0]['curve']={'ease':[.12,.87]}
    doc['changes']='Retime the first six frames only'
    b=run(root,'v2',doc,root/'v1')
    if (a['outputs']['model']['sha256']!=b['outputs']['model']['sha256']
        or a['outputs']['video']['sha256']==b['outputs']['video']['sha256']
        or b['outputs']['video']['reused_frames']!=[0,6,7,8,9,10,11]):
        raise RuntimeError('Unexpected timeline invalidation')
    return [a,b]


def sofa(root):
    start(root,'sofa','text',['model','still'])
    doc=api.produce(example='sofa')
    doc['still']=dict(width=448,height=280,spp=4,renderer='trace')
    doc['modifiers']={'Seat_1':[dict(op='dab',center_m=[.3725,-.101,.4325],
                                     radius_m=.23,offset_m=[0,0,-.013],falloff='smooth')]}
    a=run(root,'v1',doc)
    doc['modifiers']['Seat_1'][0]['offset_m'][-1]=-.029
    doc['changes']='Deepen one seat impression by 16 mm'
    b=run(root,'v2',doc,root/'v1')
    if b['changed']!=['Seat_1'] or b['outputs']['model']['build']['parts_rebuilt']!=['Seat_1']:
        raise RuntimeError('Unexpected geometry invalidation')
    return [a,b]


def legacy(root,previous):
    out={}
    for item,rev in [('planter','r2'),('sofa','r5')]:
        original=previous/item/rev
        target=root/item
        result=api.forge(original/'recipe.json',target)
        fresh=target/read(result['report'])['frames'][0]['model']
        if fingerprint(fresh)!=fingerprint(original/'model.glb'):
            raise RuntimeError('Legacy geometry or material drift: '+item)
        check=api.deliver(original/'revision',original/'assessment/observations.json',
                          intent=original.parent/'intent.json',model=original/'model.glb',
                          production=original,review=original/'assessment/production.json',check=True)
        out[item]=dict(model_sha256=fingerprint(fresh),original_check=check.get('delivery_allowed'),
                       blockers=check.get('blockers',[]))
    return out


def benchmark(previous,root):
    """Measure the same post-model workflow with and without resident camera sessions."""
    from tuligo.engine.cinematography import render
    record=_link(previous)['record']
    cfg=record['plan']['video']
    cold,hot=[],[]
    expected=record['media']['video']
    for i in range(3):
        for resident in ([False,True] if i%2==0 else [True,False]):
            dest=root/('resident' if resident else 'serial')/str(i)
            dest.parent.mkdir(exist_ok=True)
            start=time.perf_counter()
            result=render('video',cfg,previous/'model.glb',dest,record['intent'],
                          read(previous/'art.json'),resident=resident)
            elapsed=time.perf_counter()-start
            if (result['blockers'] or result['frame_sha256']!=expected['frame_sha256'] or
                    result['sha256']!=expected['sha256'] or result['reused_frames']):
                raise RuntimeError('Serial and resident frames or encoded bytes differ')
            (hot if resident else cold).append(elapsed)
            print(dest,round(elapsed,3),flush=True)
    return dict(scope='GLB to MP4 including frame checks and encoding, no modeling or cache hits',
                serial_s=cold,resident_s=hot,median_speedup=statistics.median(cold)/statistics.median(hot),
                serial_median_s=statistics.median(cold),resident_median_s=statistics.median(hot),
                frames=expected['frames'],sha256=expected['sha256'],frame_sha256=expected['frame_sha256'],
                config=cfg,model_sha256=record['files']['model.glb'])


if __name__=='__main__':
    parser=ArgumentParser(description=__doc__)
    parser.add_argument('new',type=Path)
    parser.add_argument('--case',choices=['footing','planter','sofa','all'],default='all')
    parser.add_argument('--legacy',type=Path,help='Optional existing film-dev5 dataset')
    parser.add_argument('--benchmark',type=Path,help='Benchmark a previous planter/video revision only')
    args=parser.parse_args()
    root=args.new.resolve()
    root.mkdir(parents=True)
    results=dict(version=__version__,delivery_allowed=False)
    if args.benchmark:
        results['benchmark']=benchmark(args.benchmark.resolve(),root)
        save(root/'results.json',results)
        raise SystemExit(0)
    for case in (footing,planter,sofa):
        if args.case in ('all',case.__name__):
            results[case.__name__]=case(root/case.__name__)
            print(case.__name__,'passed',flush=True)
    if args.legacy:
        results['legacy']=legacy(root/'legacy',args.legacy.resolve())
        print(json.dumps(results['legacy']),flush=True)
    save(root/'results.json',results)
