"""Build a calibrated head with separate optical layers and render with Tuligo."""
import argparse
import base64
import json
from pathlib import Path
import shutil
import struct
import subprocess
from tempfile import TemporaryDirectory
import time
import zlib
import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter
import scaffold as g
import eyes

g.palette.update({'Roots':('ffffff',.54,0,'Roots'),'Locks':('ffffff',.55,0,'Roots')})

def lighting(samples,uv,normals,points):
    """Robust first-order spherical harmonic estimate in log luminance.
    Reject hair, eye makeup, lips, nostrils and near-grazing samples.
    """
    x,y=(uv*g.dim).T
    rgb=samples[y.astype(int),x.astype(int)].astype(float)/255.
    L=(rgb**2.2) @ [.2126,.7152,.0722]
    dx=abs(x-544)
    valid=((points[:,2]>43)&(normals[:,2]>.31)&(dx<322)&(y>220)&(y<1050)
        &((y<380)|(y>573))&((y<739)|(y>790)|(dx>90))
        &((y<823)|(y>962)|(dx>158))&(L>.235)&(L<.845))
    X=np.column_stack([np.ones(len(x)),normals])
    a=X[valid]
    b=np.log(L[valid])
    if len(a)<200: raise ValueError('Insufficient calibrated skin samples')
    weights=np.ones_like(b)
    for _ in range(6):
        wt=a.T*weights
        coeff=np.linalg.solve(wt@a+np.diag([0,18,18,35]),wt@b)
        weights=np.minimum(1.,.068/(abs(b-a@coeff)+1e-5))
    # Smooth only the fitted illumination over the UV chart. Low-confidence
    # regions fade toward neutral. The same chart is shared below the jaw.
    visible=(points[:,2]>27)&(normals[:,2]>.04)&(y<1130)
    xy=np.rint(uv[visible]*[32,44]).astype(int)
    loc=tuple(xy[:,::-1].T)
    target=np.median(b)
    pred=(X@coeff-target)[visible]
    v=np.zeros((45,33)); count=np.zeros_like(v)
    np.add.at(v,loc,pred)
    np.add.at(count,loc,1.)
    field=gaussian_filter(v,1.06)/(gaussian_filter(count,1.06)+3.)
    # Match calibrated neck swatches with diffuse cheek value, preserving
    # shadows cast by the actual jaw during rendering.
    swatch=samples[1170:1270:4,410:680:4].astype(float)/255.
    neck=np.log(np.median((swatch**2.2) @ [.2126,.7152,.0722]))-target
    blend=g.smooth((np.linspace(0,1448,45)[:,None]-1020)/127)
    field=field*(1.-blend)+neck*blend
    report=dict(samples=len(a),log_sh=coeff.tolist(),neck_log_offset=float(neck),
                median_abs_log_error=float(np.median(abs(a@coeff-b))))
    return (field*.82).astype('<f4'),report

def png(w,h,c,buf):
    def chunk(name,d):
        return struct.pack('>I',len(d))+name+d+struct.pack('>I',zlib.crc32(name+d))
    pitch=w*c
    assert len(buf)==pitch*h
    rows=b''.join(b'\0'+buf[k:k+pitch] for k in range(0,len(buf),pitch))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6 if c==4 else 2,0,0,0))+
            chunk(b'IDAT',zlib.compress(rows,4))+chunk(b'IEND',b''))

def bake(source,output,p,f,uv,regions):
    face=np.unique(f[regions==0])
    with Image.open(source/'skin.png') as chart:
        if list(chart.size)!=list(g.dim): raise ValueError('Wrong UV chart size')
        rgb=np.asarray(chart.convert('RGB'))
    field,report=lighting(rgb,uv[face],g.normals(p,f)[face],p[face])
    print('Lighting',report,flush=True)
    with TemporaryDirectory(dir=output) as folder:
        baker=Path(folder)/'bake.exe'
        subprocess.run(['rustc','--edition=2021','-O',Path(__file__).with_name('material.rs'),'-o',baker],check=True)
        raw=subprocess.run([baker],input=rgb.tobytes()+field.tobytes(),stdout=subprocess.PIPE,check=True).stdout
    maps={}
    off=0
    for name,w,h,c in [('Skin',1086,1448,3),('SkinNormal',1086,1448,3),('SkinMR',1086,1448,3),
                       ('Cards',1024,512,4),('Roots',1024,512,4),('FiberNormal',1024,512,3),('Iris',512,512,3)]:
        end=off+w*h*c
        maps[name]=png(w,h,c,raw[off:end])
        off=end
    assert off==len(raw)
    return maps,report

def taper_jaw(p):
    """Narrow the lower face in head space, fading into the ears and neck."""
    x,y,z=p.copy().T
    w=g.smooth((-y-12)/51)*g.smooth((y+148)/39)*g.smooth((z+10)/48)
    side=g.smooth((np.abs(x)-15)/32)
    p[:,0]-=x*w*(.146*side+.093*g.smooth((-y-78)/29))
    chin=g.smooth((-y-78)/32)*g.smooth((z-27)/43)*g.smooth((y+151)/35)
    p[:,1]-=chin*(3.6+2.4*np.exp(-(x/20)**2))
    p[:,2]+=2.1*chin-1.9*w*side

def square_jaw(p):
    """Broaden the mandibular angles and level the chin in head space."""
    x,y,z=p.copy().T
    a=np.abs(x)
    lower=g.smooth((-y-30)/57)**1.45
    jaw=lower*g.smooth((y+125)/33)*g.smooth((z+24)/45)
    p[:,0]+=np.sign(x)*10.2*jaw*g.smooth((a-16)/36)
    p[:,1]-=1.85*jaw*g.smooth((a-30)/21)
    chin=g.smooth((-y-80)/25)*g.smooth((z-35)/37)*g.smooth((y+145)/24)
    p[:,0]+=x*.26*chin*np.exp(-(a/33)**4)
    p[:,1]+=chin*3.25*np.exp(-(a/28)**2)
    p[:,2]+=chin*1.85

def natural_jaw(p):
    """A soft square outline with a continuous cheek-to-jaw taper."""
    from scipy.interpolate import PchipInterpolator
    x,y,z=p.copy().T
    a=np.abs(x)
    # Use the measured cheek, jaw angle and chin levels as control stations.
    # Keep the width change low at the ear and smoothly distribute it below.
    stations=-g.S[g.border[7:19],1]
    offsets=PchipInterpolator(stations,[0.,.6,1.1,1.9,3.5,4.7,4.1,3.2,2.8,2.,.6,0.])
    spread=offsets(np.clip(-y,stations[0],stations[-1]))
    side=g.smooth((a-15)/31)*g.smooth((z+22)/44)
    p[:,0]+=np.sign(x)*spread*side
    lower=g.smooth((-y-73)/38)*g.smooth((y+148)/30)*g.smooth((z-20)/49)
    p[:,0]+=x*lower*.125*np.exp(-(a/33)**4)
    p[:,1]+=lower*(2.4+1.8*np.exp(-(a/29)**2))
    p[:,2]-=lower*.95
    # Keep the corners of the mouth in proportion with the broader lower face.
    lips=g.gauss(a,y,0,-70,33,14)*g.smooth((z-60)/22)
    p[:,0]+=x*.075*lips
    p[:,2]-=.85*lips
    p[:,2]+=1.65*g.gauss(a,y,43,-29,18,23)*g.smooth((z-18)/32)

def create(source,output,shape='original'):
    t=time.perf_counter()
    g.calibrate(source)
    p,f,uv,regions=g.skull()
    maps,fit=bake(source,output,p,f,uv,regions)
    if shape=='tapered':
        taper_jaw(p)
    elif shape=='square':
        square_jaw(p)
    elif shape=='natural':
        natural_jaw(p)
    fit['shape']=shape
    scene=g.Scene()
    eyes.fit(scene,p,f,uv,regions)
    nn=g.normals(p,f[regions!=3])
    x,y,d=p.T
    neck=np.column_stack([546+201*np.tanh(x/45),1156+np.clip((-y-92)*1.7,0,128)-.61*np.abs(x)])/g.dim
    shared=np.intersect1d(f[regions==0],f[regions==1])
    low=shared[y[shared]<-46]
    distance,ii=g.cKDTree(p[low]).query(p)
    blend=g.smooth(distance/14)
    neck=uv[low[ii]]*(1-blend[:,None])+neck*blend[:,None]
    neck[shared]=uv[shared]
    for i,(name,mat) in enumerate([('Face','Portrait'),('Neck','Portrait'),('Cranium','Hair')]):
        v,fi=np.unique(f[regions==i],return_inverse=True)
        scene.add(name,mat,p[v],fi.reshape(-1,3),(neck if i==1 else uv)[v],nn[v])
    for sg in [-1,1]:g.ear(scene,sg,False)
    clay=g.Scene()
    for (name,mat),entries in scene.by.items():
        if mat in ('Lash','Cornea'):continue
        for part in entries:clay.add(name,'WarmClay',*part)
    clay.save(output/'clay.glb',{})
    g.torso(scene)
    g.groom(scene)
    scene.save(output/'Yan.glb',maps)
    counts={n+'_'+m:sum(len(a[1]) for a in parts) for (n,m),parts in scene.by.items()}
    fit.update(triangles=sum(counts.values()),meshes=counts,build_seconds=round(time.perf_counter()-t,3))
    print('Yan',fit['triangles'],'triangles',fit['build_seconds'],'s',flush=True)
    (output/'build.json').write_text(json.dumps(fit,indent=2))

def backdrop(model,target,angle):
    # Append only a backdrop for offline studio photography. Keep the same
    # meshes and material bytes as the exported, free-standing model.
    th=np.radians(angle)
    c,s=np.cos(th),np.sin(th)
    bg=np.array([[-950,-950,-460],[950,-950,-460],[950,950,-460],[-950,950,-460]])@np.array([[c,0,-s],[0,1,0],[s,0,c]])
    stage=g.Scene()
    stage.add('Studio','Background',bg,[[0,1,2],[0,2,3]],[[0,0],[1,0],[1,1],[0,1]])
    stage.save(target,{})
    def read(path):
        raw=path.read_bytes()
        n=struct.unpack_from('<I',raw,12)[0]+20
        return json.loads(raw[20:n]),raw[n+8:]
    doc,buf=read(model)
    st,extra=read(target)
    doc.setdefault('images',[])
    doc.setdefault('textures',[])
    for view in st['bufferViews']:view['byteOffset']+=len(buf)
    for acc in st['accessors']:acc['bufferView']+=len(doc['bufferViews'])
    st['images'][0]['bufferView']+=len(doc['bufferViews'])
    st['textures'][0]['source']+=len(doc['images'])
    st['materials'][0]['pbrMetallicRoughness']['baseColorTexture']['index']+=len(doc['textures'])
    pr=st['meshes'][0]['primitives'][0]
    pr['indices']+=len(doc['accessors'])
    for a in pr['attributes']:pr['attributes'][a]+=len(doc['accessors'])
    pr['material']+=len(doc['materials'])
    st['nodes'][0]['mesh']+=len(doc['meshes'])
    doc['scenes'][0]['nodes'].append(len(doc['nodes']))
    for k in ('nodes','meshes','accessors','materials','textures','images','bufferViews'):doc[k]+=st[k]
    doc['buffers'][0]['byteLength']=len(buf)+len(extra)
    j=json.dumps(doc,separators=(',',':')).encode()
    j+=b' '*(-len(j)%4)
    with target.open('wb') as f:
        f.write(struct.pack('<4sIIII',b'glTF',2,28+len(j)+len(buf)+len(extra),len(j),0x4e4f534a))
        f.write(j)
        f.write(struct.pack('<II',len(buf)+len(extra),0x004e4942))
        f.write(buf)
        f.write(extra)

def render(source,output,exe,mode,angle,width,spp):
    clay=mode=='clay'
    old=mode=='before'
    close=mode in ('eyes','detail')
    model=(source if old else output)/('clay.glb' if clay else 'Yan.glb')
    label=mode+str(angle)
    th=np.radians(angle)
    center=[.013,0.,-.032] if not close else [.085,0.,.002 if mode=='eyes' else -.027]
    eye=[center[0]+1.20*np.cos(th),1.20*np.sin(th),center[2]+(.04 if clay else .163)]
    ratio=.55 if mode=='eyes' else 1.25
    height=round(width*ratio)
    shot=dict(eye_m=eye,target_m=center,sensor_mm=36,lens_mm=428 if mode=='eyes' else 284 if close else 150 if clay else 176,height_ratio=height/width)
    art=dict(glb_materials=True,ray_scale=8,exposure=.66,fill=.31,contrast=1.004,grain=.0006,bloom=.016,softboxes=[
        dict(azimuth_deg=51,elevation_deg=32,size_deg=[56,43],radiance=[7.,7.2,7.7]),
        dict(azimuth_deg=-135,elevation_deg=40,size_deg=[27,36],radiance=[18,18,19]),
        dict(azimuth_deg=149,elevation_deg=21,size_deg=[20,44],radiance=[15,21,23])])
    if clay:
        art.update(fill=.22,exposure=.63,contrast=1.065)
        art['softboxes'][0].update(azimuth_deg=angle-55,elevation_deg=32,radiance=[8,7.7,7.5])
    elif not old:
        art.update(subsurface={'Portrait':dict(weight=.12,mean_free_path_m=.00078,albedo=[.88,.62,.50])},
            materials={'Cornea':dict(transmission=1.,ior=1.376,roughness=0.,metallic=0.)})
    if not clay:
        art['softboxes'].append(dict(azimuth_deg=-8,elevation_deg=6,size_deg=[11,8],radiance=[17,19,24]))
    if mode in ('left','right'):
        art.update(fill=.21)
        art['softboxes'][0].update(azimuth_deg=-54 if mode=='left' else 54,elevation_deg=24)
    (output/(label+'.json')).write_text(json.dumps(dict(art=art,shot=shot,width=width,height=height,spp=spp),indent=2))
    with TemporaryDirectory(dir=output) as tmp:
        tmp=Path(tmp)
        backdrop(model,tmp/'studio.glb',angle)
        (tmp/'art.json').write_text(json.dumps(art))
        (tmp/'shot.json').write_text(json.dumps(shot))
        out=tmp/'out'
        args=[exe,'trace',tmp/'studio.glb',out,'--art',tmp/'art.json','--shot',tmp/'shot.json','--no-floor','--stream-glb','--width',str(width),'--height',str(height),'--spp',str(spp),'--json']
        start=time.perf_counter()
        info=subprocess.run(args,capture_output=True,encoding='utf8',errors='replace')
        if info.returncode:
            print(info.stdout[-860:],info.stderr[-1200:])
            raise SystemExit(info.returncode)
        elapsed=round(time.perf_counter()-start,3)
        shutil.copyfile(out/'frames/000000.png',output/(label+'.png'))
        print(label,width,height,spp,'spp',elapsed,'s',flush=True)
        with (output/'timings.jsonl').open('a') as log:
            print(json.dumps(dict(view=label,width=width,height=height,spp=spp,seconds=elapsed)),file=log)
        metrics=json.loads(info.stdout)['result'].get('metrics',{})
        if metrics.get('subsurface_walk'):print('subsurface_walk enabled')

def preview(output):
    template=Path(__file__).with_name('viewer.html').read_text(encoding='utf8')
    model=base64.b64encode((output/'Yan.glb').read_bytes()).decode('ascii')
    (output/'view.html').write_text(template.replace('__GLB__',model),encoding='utf8')

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('source',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--exe',type=Path)
    parser.add_argument('--build',action='store_true')
    parser.add_argument('--shape',choices=['original','tapered','square','natural'],default='original')
    parser.add_argument('--preview',action='store_true')
    parser.add_argument('--views',nargs='*',default=[],help='mode/angle/width/spp')
    args=parser.parse_args()
    source=args.source.resolve()
    output=args.output.resolve()
    if source==output:parser.error('Use a separate directory for the new model')
    output.mkdir(parents=True,exist_ok=True)
    if args.build:create(source,output,args.shape)
    for item in args.views:
        mode,ang,width,spp=item.split('/')
        if mode not in ('Yan','before','left','right','eyes','detail','clay'):
            parser.error('Unsupported view '+mode)
        render(source,output,args.exe or 'tuligo-native',mode,int(ang),int(width),int(spp))
    if args.preview:preview(output)
