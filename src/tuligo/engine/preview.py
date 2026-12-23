"""Stateless, generator-neutral studio PNGs. The project renderer stays independent."""
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

import numpy as np
from .glb import read_glb
from .quality import fingerprint


def executable(tmp):
    runtime=Path(__file__).resolve().with_name("runtime")
    checkout=runtime.parents[3]
    if (checkout/"pyproject.toml").is_file() and runtime.parents[2].name=="src":
        # Reuse dependency artifacts of a local native build when available.
        native=checkout/"build/native"
        default=native if (native/"release/.aec-release-v1.json").is_file() else checkout/"build/quick"
    else:
        default=Path.home()/".cache/aec-studio/target"
    target=Path(os.environ.get("CARGO_TARGET_DIR",default)).resolve()
    env=dict(os.environ,CARGO_TARGET_DIR=str(target),TEMP=str(tmp),TMP=str(tmp))
    # Only compile this renderer. Cargo tracks source changes; no full project or GPU build.
    run=subprocess.run(["cargo","build","--offline","--locked","--release","--quiet","--bin","glance"],
                       cwd=runtime,env=env,capture_output=True)
    if run.returncode:
        raise RuntimeError(run.stderr.decode("utf8","replace")[-1000:])
    return target/"release"/("glance.exe" if os.name=="nt" else "glance")


def serialize(scene,tmp):
    maps={}
    materials=[]
    notices=set()
    anchor=None
    def write(buf,i,pi,part,m,faces,tri):
        nonlocal anchor
        if anchor is None:
            anchor=tri[0,0].copy()
        attrs=part["attributes"]
        size=buf.doc["accessors"][attrs["POSITION"]]["count"]
        if any(buf.doc["accessors"][idx]["count"]!=size for idx in attrs.values()):
            raise ValueError(f"Node {i}, primitive {pi}: unequal attribute counts. Run tuligo validate first.")
        def texture(ref):
            if not ref:
                return None
            if ref.get('texCoord',0)!=0 or 'TEXCOORD_0' not in attrs or ref.get('extensions'):
                notices.add("Only untransformed TEXCOORD_0 is supported.")
                return None
            tex=buf.doc['textures'][ref['index']]
            if 'source' not in tex:
                notices.add("Compressed texture extensions are not decoded.")
                return None
            idx=tex['source']
            if idx not in maps:
                im=buf.doc['images'][idx]
                if 'bufferView' not in im or im.get('mimeType') not in ('image/jpeg','image/png'):
                    notices.add("Only embedded PNG and JPEG buffer views are sampled.")
                    return None
                (tmp/f"map{len(maps)}").write_bytes(buf.view(im['bufferView']))
                maps[idx]=len(maps)
            return maps[idx]
        mat=buf.doc['materials'][part['material']] if 'material' in part else {}
        if mat.get('alphaMode','OPAQUE')!='OPAQUE' or mat.get('extensions'):
            notices.add("Preview treats surfaces as opaque, without material extensions.")
        pbr=mat.get('pbrMetallicRoughness',{})
        color=np.asarray(pbr.get('baseColorFactor',[1.,1.,1.,1.])[:3],dtype=float)
        normal=mat.get("normalTexture",{})
        material=dict(name=mat.get("name",""),rgb=texture(pbr.get('baseColorTexture')),mr=texture(pbr.get('metallicRoughnessTexture')),
                      normal=texture(normal),strength=normal.get('scale',1),
                      metal=pbr.get('metallicFactor',1),rough=pbr.get('roughnessFactor',1))
        if not mat:
            color=np.array([0.62,0.66,0.70])
            material.update(metal=0.,rough=0.7)
        out=np.zeros((*faces.shape,12),dtype='<f4')
        out[:,:,:3]=tri-anchor
        out[:,:,8:11]=color
        out[:,:,11]=len(materials)
        materials.append(material)
        if 'COLOR_0' in attrs:
            out[:,:,8:11]*=buf.array(attrs['COLOR_0'])[faces][:,:,:3]
        if 'TEXCOORD_0' in attrs:
            out[:,:,6:8]=buf.array(attrs['TEXCOORD_0'])[faces]
        if 'NORMAL' in attrs:
            normals=buf.array(attrs['NORMAL'])@np.linalg.inv(m[:3,:3])
            normals/=np.maximum(np.linalg.norm(normals,axis=1,keepdims=True),1.e-15)
            out[:,:,3:6]=normals[faces][:,:,[0,2,1]]*[1,-1,1]
        else:
            a,b,c=tri.transpose(1,0,2)
            out[:,:,3:6]=np.cross(b-a,c-a)[:,None,:]
        if not np.isfinite(out).all():
            raise ValueError("Non-finite vertex attributes")
        dest.write(out.tobytes())
    with (tmp/"scene.bin").open("wb") as dest:
        nodes,_=read_glb(scene,indexed=True,primitive=write)
    return materials,[f"map{i}" for i in range(len(maps))],sorted(notices),len(nodes)


def preview(scene,output,*,width=720,height=None,samples=1,azimuth=None,elevation=None,
            light=-136,exposure=1,no_floor=False,replace=False,turntable=False,
            style="studio",site_outline=False,frame_fill=.87,detail=None):
    src=Path(scene).resolve(strict=True)
    out=Path(output).absolute()
    if out.suffix.lower()!='.png' or src==out.resolve() or out.is_symlink():
        raise ValueError("Choose a separate PNG output")
    if out.exists():
        with out.open("rb") as previous:
            if not replace or previous.read(8)!=bytes.fromhex("89504e470d0a1a0a"):
                raise FileExistsError("Use a new output or --replace for an existing PNG")
    if height is None:height=max(64,round(width*0.75))
    if azimuth is None:azimuth=-90 if turntable else -58
    if elevation is None:elevation=8 if turntable else 26
    if style not in ("studio","watercolor") or not 0 < frame_fill <= 1:
        raise ValueError("Use studio or watercolor with 0 < frame_fill <= 1")
    if site_outline and (style!="watercolor" or elevation!=90):
        raise ValueError("Use --site-outline with --style watercolor --elevation 90")
    if detail is not None and not (len(detail)==3 and 0<=detail[0]<=1 and 0<=detail[1]<=1 and 1<=detail[2]<=100):
        raise ValueError("Use --detail with X and Y in [0,1] and zoom in [1,100]")
    offsets=(0,45,90,180) if turntable else (0,)
    if not (64<=width<=4096 and 64<=height<=4096 and samples in (1,2) and width*height*samples**2*len(offsets)<=24_000_000):
        raise ValueError("Use 64..4096 px and <=24 M sampled pixels")
    if not all(math.isfinite(x) for x in (azimuth,elevation,light,exposure)) or not -90<=elevation<=90 or not 0<exposure<=100:
        raise ValueError("Use finite angles, elevation -90..90 and exposure (0,100]")
    out.parent.mkdir(parents=True,exist_ok=True)
    digest=fingerprint(src)
    with tempfile.TemporaryDirectory(prefix='.tuligo-',dir=out.parent) as folder:
        tmp=Path(folder)
        materials,textures,warnings,objects=serialize(src,tmp)
        if site_outline and not any(m["name"] in ("Walk","Grove","Lawn","Deck","Planting") for m in materials):
            raise ValueError("No Tuligo landscape surface materials found for --site-outline")
        settings=dict(width=width,height=height,samples=samples,azimuth=azimuth,elevation=elevation,
                      style=style,site_outline=site_outline,frame_fill=frame_fill,detail=detail,
                      light=light,exposure=exposure,floor=not no_floor,materials=materials,textures=textures)
        renderer=executable(tmp)
        proof=tmp/"proof.png"
        if turntable:
            from PIL import Image
            from .reconstruction import _board, _photo
            tiles=[]
        # Keep the lighting relative to the viewer. Share one serialized mesh and texture set.
        for offset in offsets:
            settings.update(azimuth=azimuth+offset,light=light+offset)
            (tmp/"settings.json").write_text(json.dumps(settings,allow_nan=False),"utf8")
            job=subprocess.run([str(renderer)],cwd=tmp,capture_output=True)
            if job.returncode:
                raise RuntimeError(job.stderr.decode("utf8","replace")[-650:])
            if turntable:
                tiles.append((f"Azimuth {azimuth+offset:g} deg",_photo(proof)))
        if turntable:
            _board(proof,tiles)
            with Image.open(proof) as board:
                width,height=board.size
        if digest!=fingerprint(src):
            raise RuntimeError("Input changed during preview")
        if replace:
            os.replace(proof,out)
        else:
            with proof.open('rb') as f,out.open('xb') as dest:
                shutil.copyfileobj(f,dest)
    return dict(output=str(out),width=width,height=height,scene_sha256=digest,objects=objects,
                **(dict(detail=detail) if detail is not None else {}),
                **(dict(azimuths=[azimuth+d for d in offsets],elevation=elevation) if turntable else {}),
                **(dict(azimuth=azimuth,elevation=elevation,light=light,frame_fill=frame_fill,
                        site_outline=site_outline) if style=="watercolor" else {}),
                renderer="Rust "+style,textures=len(textures),warnings=warnings)

