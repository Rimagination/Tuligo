"""Small per-deliverable build ledger. Python 3.11+. No jobs run here."""
from pathlib import Path
import json,hashlib,argparse,shutil
from datetime import datetime, timezone
DEFAULT=Path(__file__).resolve().parents[1]/'standard.json'

def read(p):
    return json.loads(p.read_text('utf-8-sig'))
def digest(p):
    if not p.is_file() or p.stat().st_size==0: raise ValueError('missing or empty: '+str(p))
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def signature(value):
    return hashlib.sha256(json.dumps(value,sort_keys=True,ensure_ascii=False).encode()).hexdigest()

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('root',type=Path)
    ap.add_argument('action',choices=['init','plan','record'])
    ap.add_argument('target',nargs='?')
    ap.add_argument('--products',nargs='+')
    ap.add_argument('--evidence',nargs='+')
    ap.add_argument('--series',help='Inspect or register a verified still delivery from proof.py')
    a=ap.parse_args()
    root=a.root.resolve()
    profile=root/'project.json'
    if a.series:
        from tuligo.engine import delivery
        if a.action=='init' or a.target!='still' or a.products:
            ap.error('--series is for plan/record still and supplies the products')
        try:
            data=delivery.verified(root,a.series)
        except (ValueError,OSError) as e:
            print(json.dumps(dict(request='still',series=a.series,cache_hit=False,
                             action='verify_inputs',reason=str(e)),ensure_ascii=False))
            raise SystemExit(2)
        policy=read(root/'review.json') if (root/'review.json').exists() else {}
        action=delivery.review_action(data['nodes'],policy)
        if a.action=='plan':
            print(json.dumps(dict(request='still',series=a.series,action=action,
                             scope='verified_render',visual_review_required=True,
                             engineering_review=data['engineering_review'],
                             routes=data['routes']),ensure_ascii=False))
            return
        if action!='unchanged':
            ap.error('The current review policy differs from the original series')
        if not a.evidence:
            ap.error('Include independent review evidence when registering a still')
        a.products=['rounds/'+name for name in data['files'] if name.endswith(('.png','.jpg'))]
        a.evidence.extend('rounds/'+name for name in data['files'] if not name.endswith(('.png','.jpg')))
        a.evidence.append(str(delivery.receipt(root,a.series).relative_to(root)))
    if a.action=='init':
        root.mkdir(parents=True,exist_ok=True)
        if profile.exists():raise FileExistsError(profile)
        shutil.copyfile(DEFAULT,profile)
        print(profile)
        return
    settings=read(profile)
    targets=settings['targets']
    if a.target not in targets: ap.error('target: '+', '.join(targets))
    state=root/'.studio'/'ledger.json'
    history=read(state) if state.is_file() else {}
    memo={}
    def fingerprint(name):
        p=(root/name).resolve()
        if p not in memo:memo[p]=digest(p)
        return memo[p]
    def visit(key,chain=()):
        if key in chain:raise ValueError('dependency cycle')
        spec=targets[key]
        upstream={}
        for pred in spec['depends']:
            ready,reason,ticket=visit(pred,chain+(key,))
            if not ready:return False,reason,None
            upstream[pred]=ticket
        hashes={}
        missing=[]
        for path in spec['inputs']:
            try:hashes[path]=fingerprint(path)
            except (ValueError,FileNotFoundError):missing.append(path)
        if missing:return False,{'target':key,'missing':missing},None
        if not hashes:raise ValueError('declare inputs for '+key)
        for path in spec['inputs']:
            if Path(path).name!='assets.lock.json':continue
            from tuligo.engine.shelf import Shelf
            shelf=Shelf(*(root/p for p in settings.get('catalogs',[])))
            for k,locked in read(root/path).items():
                entry,asset=shelf.items.get(k,(None,None))
                if entry!=locked or not asset.is_file() or asset.stat().st_size==0 or fingerprint(asset)!=locked['sha256']:
                    return False,{'target':key,'asset_changed':k},None
        build=dict(inputs=hashes,upstream=upstream,policy=spec['policy'],revision=settings['revision'])
        last=history.get(key,{})
        if a.action=='record' and key==a.target:
            if not a.products or not a.evidence:ap.error('record requires --products and --evidence')
            paths=a.products+a.evidence
            files=[(root/p).resolve() for p in paths]
            if len(set(files))!=len(files) or any(p in memo or not p.is_relative_to(root) or p in [state,profile] for p in files):
                raise ValueError('use distinct project-local output and evidence files, separate from inputs')
            last={'build':build,'products':{p:fingerprint(p) for p in a.products},
                  'evidence':{p:fingerprint(p) for p in a.evidence},
                  'recorded':datetime.now(timezone.utc).isoformat()}
            if a.series:
                last['series']=a.series
            history[key]=last
            state.parent.mkdir(exist_ok=True)
            tmp=state.with_suffix('.tmp')
            tmp.write_text(json.dumps(history,ensure_ascii=False,indent=2)+'\n','utf8')
            tmp.replace(state)
            print(key,'recorded; this is not sign-off')
        if key=='still' and last.get('series'):
            from tuligo.engine import delivery
            try:
                delivery.verified(root,last['series'])
            except (ValueError,OSError) as e:
                return False,{'target':key,'stale':str(e)},None
        old=last.get('build',{})
        if old!=build:
            changes=[k for k in build if old.get(k)!=build[k]]
            diff=[n for n,h in hashes.items() if old.get('inputs',{}).get(n)!=h]
            return False,{'target':key,'changed':changes,'files':diff},None
        for role in ['products','evidence']:
            for path,h in last[role].items():
                try:
                    if fingerprint(path)==h:continue
                except (ValueError,FileNotFoundError):pass
                return False,{'target':key,'stale':path},None
        return True,{},signature([build,last['products']])
    ok,info,_=visit(a.target)
    print(json.dumps(dict(request=a.target,cache_hit=ok,**info),ensure_ascii=False))
    if a.action=='record' and not ok:raise SystemExit(2)
if __name__=='__main__':main()
