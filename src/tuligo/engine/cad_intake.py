"""Pure conversion and inventory. No project knowledge. Python 3.11+, ezdxf, LibreDWG."""
import argparse, json, shutil, tempfile, subprocess, collections, re, hashlib
from pathlib import Path
import ezdxf
def digest(path):
    with path.open('rb') as f: return hashlib.file_digest(f,'sha256').hexdigest()
def convert(src,out,exe):
    result={'input':src.name,'source_sha256':digest(src)}
    with tempfile.TemporaryDirectory() as temp:
        d=Path(temp)
        shutil.copyfile(src,d/'input.dwg')
        proc=subprocess.run([exe,'-o','export.dxf','input.dwg'],cwd=d,stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
        raw=proc.stdout.decode('utf8','replace')
        (out/(src.stem+'.log')).write_text(raw,'utf8')
        result.update(code=proc.returncode,warnings=len(re.findall('WARN|ERROR',raw,re.I)))
        if not (d/'export.dxf').is_file():return result
        p=out/(src.stem+'.dxf')
        shutil.copyfile(d/'export.dxf',p)
    result['dxf_sha256']=digest(p)
    try:
        doc=ezdxf.readfile(p)
        m=doc.modelspace()
        items=[{'handle':e.dxf.handle,'kind':e.dxftype(),'layer':e.dxf.layer,'xyz':list(e.dxf.insert),
            'value':e.plain_text()} for e in m.query("TEXT MTEXT")]
        (out/(src.stem+'.text.json')).write_text(json.dumps(items,ensure_ascii=False,indent=1),'utf8')
        result.update(version=doc.dxfversion,encoding=doc.encoding,units_code=doc.units,
          counts=dict(collections.Counter(e.dxftype() for e in m)),inserted_blocks=len(m.query('INSERT')),
          nonascii=sum(any(ord(c)>127 for c in e['value']) for e in items))
    except Exception as e:result.update(parse_error=str(e))
    return result
if __name__=='__main__':
    a=argparse.ArgumentParser()
    a.add_argument('source',type=Path); a.add_argument('out',type=Path)
    a.add_argument('--exe',default='dwg2dxf')
    opts=a.parse_args()
    app=shutil.which(opts.exe)
    if not app:raise SystemExit('Provide LibreDWG dwg2dxf via --exe')
    files=sorted(p for p in opts.source.iterdir() if p.suffix.lower()=='.dwg')
    if not files:raise SystemExit('No DWG')
    opts.out.mkdir(parents=True,exist_ok=False)
    results=[convert(f,opts.out,str(Path(app).resolve())) for f in files]
    report=dict(tool=subprocess.check_output([app,'--version']).decode().strip(),ezdxf=ezdxf.__version__,items=results)
    (opts.out/'inventory.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf8')
    for r in results:print(r['input'],r['code'],r['warnings'],r.get('counts',r.get('parse_error','?')))
    if any('counts' not in r or not r['counts'] or r['code'] for r in results):raise SystemExit(1)
