"""Optional external review. Delivery decisions do not depend on source classifications."""
from pathlib import Path
from collections import Counter
import argparse,time,json
from tuligo.engine.appearance import make,VIEWS,CATEGORIES,locked,check_variant
from tuligo.engine.blind_review import review,JUDGES,now
from tuligo.engine.arch_intake import write,read

def evaluate(replies):
    if len(replies)!=len(VIEWS)*len(JUDGES) or any(r['status']!='ok' for r in replies):
        raise ValueError('Missing independent verdicts')
    decisions={}; priorities=Counter()
    for i,v in enumerate(VIEWS):
        opinions=replies[i*len(JUDGES):(i+1)*len(JUDGES)]
        if i and opinions[0]['sha256']==replies[0]['sha256']:
            raise ValueError('Two distinct views are required')
        if [r['requested'] for r in opinions]!=list(JUDGES) or len({r['sha256'] for r in opinions})!=1:
            raise ValueError('Reviews must cover identical files with both models')
        decisions[v]={r['requested']:r['result']['verdict'] for r in opinions}
        for r in opinions:
            for k in set(r['result']['priority']):
                if k in CATEGORIES:priorities[k]+=1
    votes=Counter(x for row in decisions.values() for x in row.values())
    return dict(decisions=decisions,priorities=dict(priorities),render_votes=votes['render'],
        strict_uncertain=votes['uncertain']==4,no_render_votes=votes['render']==0,
        usage=dict(luna_reported=sum(r.get('tokens') or 0 for r in replies if r['requested']==JUDGES[1]),
            qoder_credits=sum(r.get('credits') or 0. for r in replies),
            unknown_tokens=sum(r.get('tokens') is None for r in replies)))

def next_state(prev,summary):
    # Use the previous two reviewers' priorities, never instructions from their text.
    out=prev.copy()
    for k,n in summary['priorities'].items():
        if n>0 and k in CATEGORIES:out[k]=min(4,out[k]+1)
    return out
def acceptable(render):
    for r in render['images'].values():
        q=r['quality']
        if q['frame']['clipped']>.012 or q['frame']['crushed']>.065 or q['structure']['span']<.135:
            return False
    return True

def agreed_priorities(replies):
    """Require agreement about a visible area within the same view."""
    common=set()
    for start in range(0,len(replies),len(JUDGES)):
        pair=replies[start:start+len(JUDGES)]
        common.update(set.intersection(*(set(r['result']['priority']) for r in pair)))
    return sorted(common.intersection(CATEGORIES))


def should_stop(row,benchmark=False):
    if benchmark:
        return row['no_render_votes'] and (row['label']=='baseline' or row['quality_pass'])
    # The base is a reference, never automatically certified as deliverable.
    return bool(row['quality_pass']) or not row['agreed']


def select(rows,benchmark=False):
    valid=[r for r in rows if r['quality_pass']]
    if not valid:return None
    if not benchmark:return valid[0]['label']
    def rank(r):
        unsure=sum(v=='uncertain' for pair in r['decisions'].values() for v in pair.values())
        return (-r['render_votes'],unsure,int(r['label'][1:]))
    return max(valid,key=rank)['label']

def execute(base,root,count,*,authorized=False,profile=None,benchmark=False):
    if root==base or base in root.parents:raise ValueError('Keep the original project read-only')
    if not (1<=count<=5):raise ValueError('Expected 1 to 5 rounds')
    if authorized:root.mkdir(exist_ok=True,parents=True)
    lock=locked(base)
    manifest=root/'source-lock.json'
    if manifest.exists():
        if read(manifest)!=lock:raise ValueError('Changed source')
    elif authorized:write(manifest,lock)
    else:raise FileNotFoundError(manifest)
    baseline=root/'baseline-verdict.json'
    if baseline.exists():
        # Old 4.2/4.3 archives did not have a mode. Only offline replay infers it.
        saved_benchmark=read(baseline).get('objective','benchmark')=='benchmark'
        if not authorized and not benchmark:
            benchmark=saved_benchmark
        if benchmark!=saved_benchmark:
            raise ValueError("Different review mode. Use a separate directory or the original mode.")
    started=now()
    path=base;state=dict.fromkeys(CATEGORIES,0);rows=[]
    for i in range(count+1):
        label='baseline' if not i else f'r{i}'
        if i:
            last=rows[-1]
            active=last['priorities'] if benchmark else dict.fromkeys(last['agreed'],1)
            new=next_state(state,{'priorities':active})
            if new==state:break
            state=new
            path=root/label
            if not path.exists() and authorized:
                print('Rendering',label,state,flush=True)
                make(base,path,state,profile=profile)
            rr=read(path/'render.json')
            if rr.get('profile')!=profile:raise ValueError('Changed appearance profile')
            check_variant(base,path,state,lock,rr)
        print('Review',label,flush=True)
        panel=review([path/(v+'.jpg') for v in VIEWS],root/label if not i else path/'panel',authorized=authorized)
        stat=evaluate(panel)
        stat.update(label=label,state=state,quality_pass=acceptable(rr) if i else None,
                    render_s=rr['elapsed_s'] if i else 0,completed=max(r['finished'] for r in panel))
        if not benchmark:
            stat.update(objective='delivery',agreed=agreed_priorities(panel))
        rows.append(stat)
        summary=root/(label+'-verdict.json')
        if not summary.exists() and authorized:write(summary,stat)
        elif read(summary)!=stat:raise ValueError("Verdict record changed")
        print(json.dumps(stat),flush=True)
        if should_stop(stat,benchmark):break
    if lock!=locked(base):raise ValueError('Source change during review')
    return dict(started=started,finished=now(),rows=rows,candidate=select(rows,benchmark),
        objective='benchmark' if benchmark else 'delivery',visual_review_required=True,
        measured_tokens_luna=sum(r['usage']['luna_reported'] for r in rows),
        unknown_token_receipts=sum(r['usage']['unknown_tokens'] for r in rows),
        qoder_credits=sum(r['usage']['qoder_credits'] for r in rows),
        render_and_checks_s=sum(r['render_s'] for r in rows))
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('base',type=Path);p.add_argument('work',type=Path)
    p.add_argument('--rounds',type=int,default=4)
    p.add_argument('--profile',choices=['park'])
    p.add_argument('--benchmark',action='store_true',
                   help='Use source classification to rank and stop an explicit discrimination experiment')
    group=p.add_mutually_exclusive_group(required=True)
    group.add_argument('--verify-only',action='store_true',help='Offline, no new model or render calls')
    group.add_argument('--authorize-reviews',action='store_true',help='Send single anonymous JPGs to Qoder and Codex')
    a=p.parse_args()
    out=execute(a.base.resolve(),a.work.resolve(),a.rounds,authorized=a.authorize_reviews,profile=a.profile,benchmark=a.benchmark)
    print(json.dumps({k:v for k,v in out.items() if k!='rows'}))
    if not a.verify_only:
        name=a.work/('run-'+str(time.time_ns())+'.json')
        write(name,out)

