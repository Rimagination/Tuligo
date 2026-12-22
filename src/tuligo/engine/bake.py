"""Bake a versioned set of MaterialCraft recipes into a portable, read-only shelf."""
import argparse, json, re, subprocess, shutil, time
from pathlib import Path
from PIL import Image, ImageStat
from tuligo.engine.materialcraft import INDEX, STORE, REV, UPSTREAM, read, write, sha, verify, exporter, locate

CHANNELS=('basecolor','normal','roughness','metallic')
def inspect(folder,size):
    files={f.stem.lower().replace('_',''):f for f in folder.glob('*.png')}
    result={}
    for ch in CHANNELS:
        f=files[ch]
        with Image.open(f) as img:
            if img.size!=(size,size):raise ValueError(f'Expected {size}x{size} {f}, got {img.size}')
            stat=ImageStat.Stat(img.convert('RGB'))
            result[ch]=dict(file=f.name,sha256=sha(f),mean=[round(t,2) for t in stat.mean],
                            sd=[round(t,2) for t in stat.stddev])
    if result['normal']['mean'][2]<140 or max(result['basecolor']['mean'])<1:raise ValueError('Check blank PBR outputs '+str(folder))
    return result
def run(recipes,work,out):
    if out.exists():raise FileExistsError('New catalog directory required: '+str(out))
    exe,lib=locate()
    verify(lib)
    rows={Path(r["file"]).stem:r for r in read(INDEX)['packages'] if r['type']=='pbr'}
    version=subprocess.check_output([exe,'--version'],text=True).strip()
    if '0.5.1' not in version:raise ValueError('Check MaterialCraft version '+version)
    runtime=sha(Path(exe))
    work.mkdir(exist_ok=True,parents=True)
    prepared=[]
    for key,recipe in read(recipes).items():
        if not re.fullmatch(r'mat\.[a-z0-9_.-]+@[1-9][0-9]*',key) or recipe['tile_m']<=0:raise ValueError(key)
        size=recipe['size'];params=recipe['params']
        if params.get('normal_format')!=1:raise ValueError('OpenGL normals required')
        src=rows[recipe['source']]
        stamp=dict(commit=REV,cli=runtime,library=sha(INDEX),recipe=recipe)
        tmp=work/key
        meta=tmp/'bake.json'
        if not meta.is_file():
            start=time.monotonic()
            exporter(exe,lib,src,tmp,size,params)
            maps=inspect(tmp,size)
            write(meta,dict(inputs=stamp,seconds=round(time.monotonic()-start,3),maps=maps))
        entry=read(meta)
        if entry['inputs']!=stamp or entry['maps']!=inspect(tmp,size):raise ValueError('Changed recipe or maps, choose a new version: '+key)
        print(key,entry['seconds'],'seconds',entry['maps']['basecolor']['mean'],flush=True)
        prepared.append((key,recipe,src,tmp,entry))
    out.mkdir(parents=True)
    catalog={}
    for key,recipe,src,tmp,baked in prepared:
        (out/key).mkdir()
        base=key.split('@')
        ids={ch:base[0]+'.'+ch+'@'+base[1] for ch in CHANNELS[1:]}
        common=dict(unit='m',source=UPSTREAM+'/blob/'+REV+'/assets/sbs/'+src['file'],license='MIT OR Apache-2.0 · MaterialCraft / see ATTRIBUTION.md')
        for ch in CHANNELS:
            stat=baked['maps'][ch]
            dest=Path(key)/(ch+'.png')
            shutil.copyfile(tmp/stat['file'],out/dest)
            row=dict(**common,file=dest.as_posix(),sha256=stat['sha256'])
            if ch=='basecolor':
                catalog[key]=dict(**row,kind='material',tags=['MaterialCraft',recipe['source'],*recipe['tags']],use=recipe['use'],
                                  tile_m=recipe['tile_m'],channels=ids,companions=list(ids.values()),normal_format='OpenGL',
                                  resolution=recipe['size'],params=recipe['params'],source_sha256=src['sha256'])
            else:
                catalog[ids[ch]]=dict(**row,kind='texture',tags=[key,ch],use=ch)
    write(out/'catalog.json',catalog)
    shutil.copyfile(recipes,out/'recipes.json')
    write(out/'build.json',dict(engine=version,commit=REV,executable_sha256=runtime,
              library_sha256=sha(INDEX),recipes_sha256=sha(recipes),
              assets={key:dict(seconds=entry['seconds'],maps=entry['maps']) for key,_,_,_,entry in prepared}))
    print('Baked',len(prepared),'materials',len(catalog),'files')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('work',type=Path);p.add_argument('output',type=Path)
    p.add_argument('--recipes',type=Path,default=STORE/'recipes.json')
    a=p.parse_args();run(a.recipes,a.work,a.output)
