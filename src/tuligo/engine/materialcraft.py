"""Inspect MaterialCraft packages, build the local catalog and bake reusable PBR maps."""
from pathlib import Path
import argparse, json, os, shutil, subprocess, time, zipfile
import xml.etree.ElementTree as ET
from collections import Counter
from tuligo.engine.shelf import sha

ROOT = Path(__file__).resolve().parents[1]
STORE = ROOT / 'assets' / 'materialcraft'
INDEX = STORE / 'index.json'
REV = '6c107abd18158fc31d986316f3ad6ac323ed809d'
UPSTREAM = 'https://github.com/storytold/materialcraft'
def read(p):
    return json.loads(p.read_text('utf-8-sig'))
def write(p, data):
    p.parent.mkdir(parents=True,exist_ok=True)
    p.write_text(json.dumps(data,ensure_ascii=False,indent=1)+'\n','utf8')
def val(n, name):
    el=n.find(name)
    return el.get('v','') if el is not None else ''
def inspect(path, lib):
    with zipfile.ZipFile(path) as z:
        if z.getinfo('package.sbs').file_size>64*1024**2: raise ValueError(path)
        xml=ET.fromstring(z.read('package.sbs'))
    graphs=xml.findall('.//content/graph')
    cats=sorted(set(filter(None,(val(g,'attributes/category') for g in graphs))))
    row=dict(file=path.relative_to(lib).as_posix(),sha256=sha(path),categories=cats,
             graphs=len(graphs),functions=len(xml.findall('.//content/function')),
             dependencies=len(xml.findall('./dependencies/dependency')))
    row['type']='pbr' if row['file'].startswith('materials/pbr/') else 'graph' if graphs else 'function' if row['functions'] else 'resource'
    if graphs:
        g=graphs[0]
        row['name']=val(g,'attributes/label') or val(g,'identifier')
        row['outputs']=[val(a,'identifier') for a in g.findall('graphOutputs/graphoutput')]
        if row['type']=='pbr':
            row['parameters']={val(a,'identifier'):next((j.get('v') for j in a.findall('defaultValue/*')),None) for a in g.findall('paraminputs/paraminput') if val(a,'identifier') not in row['outputs']}
    return row
def inventory(lib,out):
    if out.resolve()==INDEX.resolve():raise ValueError("Use a new inventory path for scans")
    if not (lib/'functions.mcraft').is_file():raise ValueError('Expected MaterialCraft assets/sbs')
    rows=[inspect(p,lib) for p in sorted(lib.rglob('*.mcraft'))]
    hashes={p.relative_to(lib).as_posix():sha(p) for p in sorted(lib.rglob('*')) if p.is_file() and p.suffix!='.mcraft'}
    counts=dict(Counter(m['type'] for m in rows))
    write(out,dict(source=UPSTREAM+'/tree/'+REV+'/assets/sbs',version='0.5.1',commit=REV,
                   counts=counts,packages=rows,resources=hashes))
    print(counts,len(hashes),'other files')
def verify(lib):
    meta=read(INDEX)
    files={r['file']:r['sha256'] for r in meta['packages']} | meta['resources']
    if set(files)!={p.relative_to(lib).as_posix() for p in lib.rglob('*') if p.is_file()}:
        raise ValueError('Library inventory has changed')
    for rel,h in files.items():
        if sha(lib/rel)!=h:raise ValueError('MaterialCraft input changed: '+rel)
def locate():
    config=Path.home()/'.cache'/'aec-studio'/'materialcraft.json'
    exe=os.getenv('MATERIALCRAFT_CLI')
    if not exe and config.is_file():
        record=read(config)
        exe=record['executable']
        if sha(Path(exe))!=record['sha256']:raise ValueError('MaterialCraft executable changed. Verify and register this build again.')
    exe=exe or shutil.which('materialcraft-cli')
    if not exe:raise FileNotFoundError('Set MATERIALCRAFT_CLI to the pinned materialcraft-cli executable')
    lib=Path(os.environ['MATERIALCRAFT_SBS_DIR']).resolve() if 'MATERIALCRAFT_SBS_DIR' in os.environ else STORE/'sbs'
    return str(Path(exe).resolve()),lib
def exporter(exe,lib,item,out,size,params):
    out.mkdir(parents=True,exist_ok=False)
    args=['export',str(lib/item['file']),str(out),'--size',str(size),'--format','png','--depth','8','--pattern','$(identifier)']
    for k,v in params.items():
        if k not in item.get('parameters',{}):raise ValueError('Unknown material parameter '+k)
        args+=['--set',k+'='+json.dumps(v,separators=(',',':'))]
    start=time.monotonic()
    p=subprocess.run([exe,*args],env={**os.environ,'MATERIALCRAFT_SBS_DIR':str(lib),'MATERIALCRAFT_COMPUTE':'cpu'},
                     capture_output=True,timeout=360)
    (out/'export.log').write_bytes(p.stdout+b'\n'+p.stderr)
    print(item['file'],round(time.monotonic()-start,2),'s',p.returncode,flush=True)
    if p.returncode:raise RuntimeError(str(out/'export.log')+' '+p.stderr.decode('utf8','replace')[-300:])
    return sorted(out.glob('*.png'))
def main():
    cli=argparse.ArgumentParser(description=__doc__)
    sub=cli.add_subparsers(dest='action',required=True)
    ix=sub.add_parser('scan');ix.add_argument('library',type=Path);ix.add_argument('output',type=Path)
    search=sub.add_parser('find');search.add_argument('term',nargs='?',default='');search.add_argument('--type');search.add_argument('--limit',type=int,default=6)
    export=sub.add_parser('export');export.add_argument('name');export.add_argument('out',type=Path);export.add_argument('--size',type=int,default=512);export.add_argument('--params',type=json.loads,default={})
    a=cli.parse_args()
    if a.action=='scan':return inventory(a.library,a.output)
    rows=read(INDEX)['packages']
    if a.action=='find':
        hits=[r for r in rows if (not a.type or r['type']==a.type) and a.term.lower() in ' '.join([r['file'],r.get('name',''),*r['categories']]).lower()]
        for r in hits[:a.limit]:print(r['type'],r['file'],','.join(r['categories'][:3]))
        print(len(hits),'packages')
    if a.action=='export':
        exe,lib=locate();verify(lib)
        item=next(r for r in rows if Path(r['file']).stem==a.name and r['type']=='pbr')
        if 'normal_format' in item['parameters']:a.params.setdefault('normal_format',1)
        exporter(exe,lib,item,a.out,a.size,a.params)
if __name__=='__main__':main()
