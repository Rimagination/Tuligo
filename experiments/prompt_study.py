"""Offline setup, neutral projections and blind score aggregation. No model or provider API."""
import argparse
import csv
from pathlib import Path
import random
import shutil
from statistics import mean, stdev
import math

import numpy as np
from PIL import Image

from tuligo import api, __version__
from tuligo.engine.camera import read, save, bounds
from tuligo.engine.glb import read_glb
from tuligo.engine.quality import fingerprint
from tuligo.engine.reconstruction import project

SEED = 560
SUBJECT = '用 Tuligo 建一个天坛祈年殿'
PROMPTS = {
    'A': SUBJECT+'。',
    'B': SUBJECT+'，要求高精度、照片级真实。',
    'C': SUBJECT+'，用于文化遗产展示，观众会拉近看，希望忠实复原实物，成图有专业摄影质感。',
}
PROMPTS['D'] = PROMPTS['C']+(
    '先读来源，核对三重檐比例、屋顶弧度、宝顶、出檐和门窗，再检查斗拱、彩画、台阶和环形石栏杆。'
    '按照片固定机位对照整体和局部，检查关键构件的数量、间距及开口。逐项修正后完善材质与光照，'
    '交付前复核模型和效果图，如实列出未验证之处。')
COMMON = (
    '统一条件：在新目录中独立完成祈年殿及祈谷坛外观，限用本目录的两张照片和资料摘录。'
    f'不得联网、读取其他任务、旧成果或历史记录。使用本机已安装的 Tuligo {__version__} 和相同插件，'
    '不改环境，不调用其他模型，不等待追问。输出 model.glb、preview.png、源文件和说明。'
    '模型使用米制，glTF Y 向上，地面 Y=0，坛台中心为原点，正面朝 +Z，单独导出建筑和坛台，不带外围场景。'
    '资料不足时报告推定或未通过的项目，保留能完成的产物。')
INPUTS = ('front.jpg','detail.jpg','sources.md')
SHOTS = {
    'front': dict(eye_m=[0,-146,7],target_m=[0,0,18],sensor_mm=36,lens_mm=46,height_ratio=.625),
    'angle': dict(eye_m=[80,-124,30],target_m=[0,0,17],sensor_mm=36,lens_mm=46,height_ratio=.625),
}
SCORES = ['shape','structure','detail','material','presentation']


def prepare(sources, out):
    for name in INPUTS[:2]:
        with Image.open(sources/name) as img:
            img.verify()
    digests = {n:fingerprint(sources/n) for n in INPUTS}
    if digests['front.jpg'] == digests['detail.jpg']:
        raise ValueError('Duplicate photographs')
    out.mkdir(parents=True,exist_ok=False)
    rng = random.Random(SEED)
    tasks = []
    names = rng.sample(range(100,1000),12)
    for repeat in range(1,4):
        for group in rng.sample(list(PROMPTS),4):
            code = 'S'+str(names.pop())
            base = out/'jobs'/code
            work = base/'work'
            work.mkdir(parents=True)
            for n in INPUTS:
                shutil.copyfile(sources/n,work/n)
            text = PROMPTS[group]+'\n\n'+COMMON
            (base/'order.txt').write_text(text,encoding='utf8')
            tasks.append(dict(id=code,group=group,repeat=repeat,order_sha256=fingerprint(base/'order.txt')))
    save(out/'protocol.json',dict(version=__version__,seed=SEED,source_sha256=digests,
                                  shots=SHOTS,tasks=tasks,prompts=PROMPTS,common=COMMON))
    for filename, fields in [('blind.csv',SCORES+['notes']),
                             ('receipts.csv',['state','model','elapsed_s','tokens','credits','notes'])]:
        with (out/filename).open('x',encoding='utf-8-sig',newline='') as f:
            w=csv.DictWriter(f,fieldnames=['id']+fields)
            w.writeheader()
            for job in sorted(tasks,key=lambda item:item['id']):
                row={'id':job['id']}
                if 'state' in fields:
                    row['state']='pending'
                w.writerow(row)
    verify(out)


def verify(out):
    doc=read(out/'protocol.json')
    if (doc['version']!=__version__ or doc['shots']!=SHOTS or len(doc['tasks'])!=12
            or doc['prompts']!=PROMPTS or doc['common']!=COMMON):
        raise ValueError('Version, camera or trial size changed')
    for repeat in range(1,4):
        assert_groups=sorted(k['group'] for k in doc['tasks'] if k['repeat']==repeat)
        if assert_groups!=sorted(PROMPTS):
            raise ValueError('Missing condition')
    if len(set(t['id'] for t in doc['tasks']))!=12:
        raise ValueError('Duplicate trial ID')
    for job in doc['tasks']:
        base=out/'jobs'/job['id']
        order=base/'order.txt'
        if fingerprint(order)!=job['order_sha256'] or order.read_text('utf8')!=PROMPTS[job['group']]+'\n\n'+COMMON:
            raise ValueError('Changed order '+job['id'])
        if any(fingerprint(base/'work'/n)!=doc['source_sha256'][n] for n in INPUTS):
            raise ValueError('Changed sources '+job['id'])
    return doc


def diagnose(scene, out):
    """No candidate-specific camera fit. Keep silhouette diagnostics separate from materials."""
    out.mkdir(parents=True,exist_ok=False)
    nodes,_=read_glb(scene)
    low,high=bounds(nodes)
    info=dict(version=__version__,sha256=fingerprint(scene),spans_m=(high-low).tolist(),
              ground_m=float(low[2]),nodes=len(nodes),shots=SHOTS,clipped={})
    for name,shot in SHOTS.items():
        mask,clipped=project(nodes,shot,(1280,800))
        Image.fromarray(np.where(mask,40,250).astype('uint8')).save(out/(name+'.png'))
        info['clipped'][name]=bool(clipped)
    del nodes
    api.preview(scene,out/'material.png',width=1280,height=800,azimuth=-90,elevation=6,light=-136,samples=2)
    save(out/'diagnostic.json',info)
    return info


def collect(out):
    doc=verify(out)
    for job in doc['tasks']:
        code=job['id']
        source=out/'jobs'/code/'work/model.glb'
        dest=out/'blind'/code
        if source.is_file():
            if dest.exists():
                if read(dest/'diagnostic.json')['sha256']!=fingerprint(source):
                    raise ValueError('Changed candidate '+code)
                continue
            diagnose(source,dest)


def summarize(out):
    doc=verify(out)
    ids={t['id'] for t in doc['tasks']}
    def rows(filename):
        with (out/filename).open(encoding='utf-8-sig',newline='') as f:
            all_rows=list(csv.DictReader(f))
        index={r['id']:r for r in all_rows}
        if set(index)!=ids or len(all_rows)!=len(ids):
            raise ValueError('Check unique IDs in '+filename)
        return index
    scores=rows('blind.csv')
    receipts=rows('receipts.csv')
    models=set()
    result={}
    for group in PROMPTS:
        metrics={k:[] for k in SCORES+['elapsed_s','tokens','credits']}
        counts=dict(pending=0,failed=0,completed=0,scored=0)
        for t in doc['tasks']:
            if t['group']!=group:
                continue
            code=t['id']
            receipt=receipts[code]
            state=receipt['state']
            if state not in ('pending','failed','completed'):
                raise ValueError('Invalid receipt '+code)
            counts[state]+=1
            if state=='pending':
                continue
            if not receipt['model'].strip():
                raise ValueError('Missing model '+code)
            models.add(receipt['model'].strip())
            for key in ('elapsed_s','tokens','credits'):
                if receipt[key].strip():
                    n=float(receipt[key])
                    if not math.isfinite(n) or n<0:
                        raise ValueError('Invalid cost or time')
                    metrics[key].append(n)
            if state=='failed' or not all(scores[code][k].strip() for k in SCORES):
                continue
            diag=read(out/'blind'/code/'diagnostic.json')
            if diag['sha256']!=fingerprint(out/'jobs'/code/'work/model.glb') or diag['shots']!=SHOTS:
                raise ValueError('Candidate changed '+code)
            for key in SCORES:
                n=int(scores[code][key])
                if not 0<=n<=4:
                    raise ValueError('Score outside 0..4')
                metrics[key].append(n)
            counts['scored']+=1
        result[group]=dict(counts=counts,metrics={
            k:dict(n=len(v),mean=mean(v) if v else None,sd=stdev(v) if len(v)>1 else None)
            for k,v in metrics.items()})
    if len(models)>1:
        raise ValueError('Mixed model settings')
    return result


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('mode',choices=['prepare','verify','diagnose','collect','summary'])
    parser.add_argument('out',type=Path)
    parser.add_argument('--sources',type=Path)
    parser.add_argument('--scene',type=Path)
    args=parser.parse_args()
    if args.mode=='prepare':
        prepare(args.sources,args.out)
    elif args.mode=='diagnose':
        print(diagnose(args.scene,args.out))
    elif args.mode=='collect':
        collect(args.out)
    elif args.mode=='summary':
        import json
        print(json.dumps(summarize(args.out),indent=2))
    else:
        print(len(verify(args.out)['tasks']),'orders checked')
