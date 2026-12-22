"""Index versioned material and mesh data."""
import json, hashlib, argparse, re, math
from pathlib import Path
BUILTIN = Path(__file__).resolve().parents[1]/'assets'/'catalog.json'
ENGINEERING = BUILTIN.parent/'engineering'/'catalog.json'
FIELD = BUILTIN.parent/'field43'/'catalog.json'

def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream,"sha256").hexdigest()

class Shelf:
    def __init__(self,*extra):
        self.items, self.loaded, self.hashes, self.used = {}, {}, {}, {}
        self.pictures={}
        for path in [BUILTIN,ENGINEERING,FIELD,*map(Path,extra)]:
            for key,v in json.loads(path.read_text("utf-8-sig")).items():
                if key in self.items or not re.fullmatch(r'[a-z0-9_.-]+@[1-9][0-9]*',key):
                    raise ValueError("duplicate/invalid asset ID: "+key)
                if v["kind"] not in ("collection","material","texture","data") or v["unit"]!="m":
                    raise ValueError("check asset type/units: "+key)
                self.items[key] = (v,(path.resolve().parent/v["file"]).resolve())

    def query(self,tags,limit):
        for k,(v,_) in sorted(self.items.items()):
            if all(t.lower() in (k+' '+' '.join(v["tags"])).lower() for t in tags):
                yield [k, v['use'], v.get('height_m'), v['license']]
                limit-=1
                if limit<=0: return

    def load(self,key,kind=None):
        v,path=self.items[key]
        if kind and kind!=v['kind']:raise ValueError(key)
        if not v.get('source') or not v.get('license'):raise ValueError('Missing provenance')
        if sha_cached(self.hashes,path)!=v['sha256']:raise ValueError('Asset changed '+key)
        if key in self.used:return path
        for entry in v.get('companions',[]):self.load(entry)
        self.used[key]=v
        return path
    def lock(self,path):
        used=dict(self.used)
        out=Path(path)
        payload=json.dumps(used,ensure_ascii=False,sort_keys=True,indent=2)+'\n'
        if out.exists() and out.read_text('utf8')!=payload: raise FileExistsError('use a new revision for '+str(out))
        out.write_text(payload,encoding='utf8')

def sha_cached(cache,p):
    if p not in cache:cache[p]=sha(p)
    return cache[p]

if __name__=="__main__":
    cli=argparse.ArgumentParser()
    cli.add_argument("tags",nargs="*")
    cli.add_argument("--catalog",action="append",default=[])
    cli.add_argument("--limit",type=int,default=5)
    cli.add_argument("--verify",action="store_true")
    a=cli.parse_args()
    s=Shelf(*a.catalog)
    for row in s.query(a.tags,a.limit):
        if a.verify:
            v,p=s.items[row[0]]
            s.load(row[0])
        print(json.dumps(row,ensure_ascii=False))
