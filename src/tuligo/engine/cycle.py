"""Freeze test data, re-open a static GLB, and compare rounds without changing the tests."""
from pathlib import Path
import argparse,hashlib,json
def sha(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def read(p):return json.loads(p.read_text('utf-8-sig'))
def save(p,d):
    p.parent.mkdir(parents=True,exist_ok=True)
    with p.open('x',encoding='utf8') as fp:json.dump(d,fp,indent=2,ensure_ascii=False,allow_nan=False)
def freeze(a):
    spec=read(a.rules)
    rows=spec['rules']
    if not rows or len(set(r['id'] for r in rows))!=len(rows):raise ValueError('missing or duplicate rules')
    if any(not r.get('source','').strip() for r in rows):raise ValueError('cite source in every rule')
    items={p.name:sha(p) for p in a.inputs}
    if len(items)!=len(a.inputs):raise ValueError('duplicate input filenames')
    save(a.lock,dict(contract_sha256=sha(a.rules),contract=a.rules.name,inputs=items,tests=len(rows)))
    print('SEALED',len(rows),'tests;',len(items),'source files')
def verify_lock(lock,contract,folder=None):
    if lock['contract_sha256']!=sha(contract):raise ValueError('contract changed; use a new comparison series')
    if folder is not None:
        for name,fp in lock['inputs'].items():
            if Path(name).name!=name or sha(folder/name)!=fp:raise ValueError('source changed: '+name)
def check(a):
    lock=read(a.lock)
    verify_lock(lock,a.rules,a.inputs)
    if a.report.exists():raise FileExistsError(a.report)
    from tuligo.engine.inspect_scene import inspect
    code=inspect(a.scene.resolve(),a.rules.resolve(),a.report.resolve())
    if not a.report.exists():raise RuntimeError('no report written')
    v=read(a.report)
    if v['scene_sha256']!=sha(a.scene) or v['contract_sha256']!=lock['contract_sha256']:raise ValueError('files changed during validation')
    return code
def run(a):
    if check(a):raise SystemExit(2)
def signature(r):
    return json.dumps(r,sort_keys=True,ensure_ascii=False,allow_nan=False)
def compare(a):
    lock=read(a.lock)
    verify_lock(lock,a.rules)
    rules=read(a.rules)['rules']
    reports=[read(p) for p in (a.before,a.after)]
    for v in reports:
        if v.get('contract_sha256')!=lock['contract_sha256'] or signature([r['rule'] for r in v['rules']])!=signature(rules):
            raise ValueError('unmatched tests')
        if any(r['id']!=r['rule']['id'] or r['state'] not in {'match','unmeasured','mismatch','review'} for r in v['rules']):
            raise ValueError('inconsistent report')
    if any(v['summary']['frame']!=reports[0]['summary']['frame'] for v in reports):raise ValueError('different frames')
    diff=dict(recovered=[],regressed=[],pending=[],stable=[])
    for b,f in zip(*[v['rules'] for v in reports]):
        key=('stable' if b['state']=='match' else 'recovered') if f['state']=='match' else ('regressed' if b['state']=='match' else 'pending')
        diff[key].append(dict(id=b['id'],before=b['state'],after=f['state']))
    totals={k:len(v) for k,v in diff.items()}
    gaps=[v.get('coverage',{}).get('gaps',[]) for v in reports]
    save(a.result,dict(contract_sha256=lock['contract_sha256'],scenes=[v['scene_sha256'] for v in reports],
        coverage_gaps=gaps,file_warnings=[v['missing'] for v in reports],totals=totals,results=diff))
    print('DELTA',totals)
    if totals['regressed'] or totals['pending'] or reports[1]['missing'] or gaps[1]:raise SystemExit(2)
if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    actions=ap.add_subparsers(required=True)
    for func,params in [(freeze,'rules lock'),(run,'rules lock scene report'),(compare,'rules lock before after result')]:
        parser=actions.add_parser(func.__name__)
        for key in params.split():parser.add_argument(key,type=Path)
        if func==freeze:parser.add_argument('inputs',nargs='+',type=Path)
        if func==run:
            parser.add_argument('--inputs',type=Path)
        parser.set_defaults(action=func)
    args=ap.parse_args();args.action(args)
