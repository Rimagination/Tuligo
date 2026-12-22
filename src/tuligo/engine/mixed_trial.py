"""Balanced single-image discrimination trial. Do not show the key or context to judges."""
import argparse
import json
import os
import random
import secrets
import subprocess
from collections import Counter
from pathlib import Path

from tuligo.engine.arch_intake import read, sha, write
from tuligo.engine.aec_release import default_target
from tuligo.engine.blind_review import JUDGES, PROMPT, now, review

VIEWS = ('Front', 'Corner')
SETS = ('previous', 'candidate', 'photo')


def validate(samples):
    pairs = Counter((r['group'], r['view']) for r in samples)
    expected = {(group,view): (2 if group=='photo' else 1)
                for group in SETS for view in VIEWS}
    if pairs != expected:
        raise ValueError('Two matched render pairs and four real controls required')
    if len({r['sha256'] for r in samples}) != 8:
        raise ValueError('Duplicate image in the trial')
    for r in samples:
        if r['group']=='photo' and not all(r.get(k) for k in ('page','author','license','license_url')):
            raise ValueError('Missing provenance for photo control')


def prepare(config, folder):
    folder.mkdir(parents=True, exist_ok=False)
    start = now()
    samples = []
    original = read(config)
    target = Path(os.environ.get('CARGO_TARGET_DIR',default_target()))
    tool = target/'release'/('proofs.exe' if os.name=='nt' else 'proofs')
    if not tool.is_file():
        raise FileNotFoundError('Build the Tuligo runtime and proofs before preparing the panel')
    seed = secrets.randbits(63)
    random.Random(seed).shuffle(original)
    for i, item in enumerate(original):
        src = (config.parent/item.pop('file')).resolve()
        if src.suffix.lower() not in ('.jpg','.jpeg','.png'):
            raise ValueError('Expected a JPEG or PNG')
        dest = folder/f'{i+1:02}.jpg'
        info = json.loads(subprocess.check_output([str(tool),str(src),str(dest),'--panel']))
        samples.append(dict(item, id=dest.stem, original=sha(src), sha256=sha(dest), export=info))
    validate(samples)
    write(folder/'key.json',dict(start=start,prepared=now(),seed=seed,items=samples,
                                 judges=JUDGES,prompt=PROMPT))


def score(samples, replies):
    validate(samples)
    if len(replies)!=len(samples)*len(JUDGES):
        raise ValueError('Incomplete panel')
    stats={m:{g:Counter() for g in SETS} for m in JUDGES}
    usage={g:dict(luna_input=0,cached=0,luna_output=0,qoder_credits=0.,
                  unknown_tokens=0,model_seconds=0.) for g in SETS}
    decisions={}
    for i,row in enumerate(samples):
        g = row['group']
        decisions[row['id']]={}
        for j,m in enumerate(JUDGES):
            r=replies[i*len(JUDGES)+j]
            if r['requested']!=m or r['sha256']!=row['sha256'] or r['status']!='ok':
                raise ValueError('Wrong judge, image, or unavailable result')
            v=r['result']['verdict']
            if v not in ('uncertain','render','photo'):
                raise ValueError('Unknown verdict')
            stats[m][g][v]+=1
            decisions[row['id']][m]=v
            u=usage[g]
            u['model_seconds']+=r['elapsed_s']
            if r.get('tokens') is None:
                u['unknown_tokens']+=1
            if m==JUDGES[1]:
                counts=r['usage']
                u['luna_input']+=counts['input_tokens']
                u['cached']+=counts.get('cached_input_tokens',0)
                u['luna_output']+=counts['output_tokens']
            else:
                u['qoder_credits']+=r.get('credits') or 0.
    sums={}
    for m,d in stats.items():
        total=sum(d.values(), Counter())
        sums[m]=dict(correct=d['photo']['photo']+d['candidate']['render']+d['previous']['render'],
                     photo_false_alarm=d['photo']['render'],uncertain=total['uncertain'],
                     fooled_new=d['candidate']['photo'],new_uncertain=d['candidate']['uncertain'])
    return dict(counts=stats,totals=sums,decisions=decisions,usage=usage,
                strict_uncertain=all(d['candidate']['uncertain']==2 for d in stats.values()),
                first=min(r['started'] for r in replies),last=max(r['finished'] for r in replies))


def run(folder,authorized=False):
    key=read(folder/'key.json')
    samples=key['items']
    validate(samples)
    if key['judges']!=list(JUDGES) or key['prompt']!=PROMPT:
        raise ValueError('The panel contract changed')
    files=[]
    for i,row in enumerate(samples):
        image=folder/f'{i+1:02}.jpg'
        if row['id']!=image.stem or sha(image)!=row['sha256']:
            raise ValueError('Image changed after preparation')
        files.append(image)
    replies=review(files,folder/'receipts',authorized=authorized)
    result=score(samples,replies)
    dest=folder/'scores.json'
    if authorized and not dest.exists():
        write(dest,result)
    if read(dest)!=result:
        raise ValueError('Recorded scores differ from individual verdicts')
    return result


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('folder',type=Path)
    action=p.add_mutually_exclusive_group(required=True)
    action.add_argument('--prepare',type=Path,metavar='CONFIG')
    action.add_argument('--authorize-reviews',action='store_true')
    action.add_argument('--verify-only',action='store_true')
    a=p.parse_args()
    if a.prepare:
        prepare(a.prepare,a.folder)
    else:
        print(json.dumps(run(a.folder,a.authorize_reviews),ensure_ascii=False,indent=2))

