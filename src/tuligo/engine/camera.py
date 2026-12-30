"""One perspective camera convention for silhouette projection and the Vulkan renderer."""
import itertools
import json
import math
from pathlib import Path
import shutil
import struct

import numpy as np

from .glb import read_glb
from .quality import fingerprint


def save(file, data):
    with file.open('x',encoding='utf8') as f:
        json.dump(data,f,ensure_ascii=False,indent=2,allow_nan=False)


def read(data):
    return data if isinstance(data,dict) else json.loads(Path(data).read_bytes())


def basis(shot):
    eye,aim = np.asarray(shot['eye_m'],float),np.asarray(shot['target_m'],float)
    if eye.shape!=(3,) or aim.shape!=(3,) or not np.isfinite([eye,aim]).all():
        raise ValueError('Use finite XYZ triples for eye_m and target_m')
    forward = aim-eye
    right = np.cross(forward,[0,0,1])
    if np.linalg.norm(right)<1.e-9:
        raise ValueError('Camera must have a nonzero horizontal view direction')
    forward /= np.linalg.norm(forward)
    right /= np.linalg.norm(right)
    roll = shot.get('roll_deg', 0.)
    if type(roll) not in (float, int) or not math.isfinite(roll):
        raise ValueError('Use a finite camera roll in degrees')
    up = np.cross(right, forward)
    if roll:
        a = math.radians(roll)
        c, s = math.cos(a), math.sin(a)
        right, up = right*c + up*s, up*c - right*s
    return eye,np.stack([right,up,forward],axis=1)


def bounds(nodes):
    return (np.min([t.min((0,1)) for t,_ in nodes.values()],axis=0),
            np.max([t.max((0,1)) for t,_ in nodes.values()],axis=0))


def camera(box, ratio=.625, azimuth=-58, elevation=21, lens=52., shot=None):
    if shot:
        data=read(shot)
        # Never import project scripts, asset catalogs or build instructions from camera data.
        allowed=('eye_m','target_m','sensor_mm','lens_mm','azimuth_deg','elevation_deg','sun_from_right','height_ratio',
                 'focus_m','f_stop','roll_deg')
        result={k:data[k] for k in allowed if k in data}
        result.setdefault('height_ratio',ratio)
        result.setdefault('sensor_mm',36.)
        result.setdefault('lens_mm',lens)
        if 'shutter_deg' in data or 'motion_from' in data:
            angle=data.get('shutter_deg')
            prev=data.get('motion_from')
            if (type(angle) not in (int,float) or not 0<angle<=360 or
                    not isinstance(prev,dict) or not prev or {'motion_from','shutter_deg'} & prev.keys()):
                raise ValueError('Specify the previous shot and a shutter angle in (0,360]')
            result.update(shutter_deg=angle,motion_from=camera(None,ratio,shot=prev))
        if 'focus_m' in data or 'f_stop' in data:
            if (not all(type(data.get(k)) in (float,int) and math.isfinite(data[k])
                        for k in ('focus_m','f_stop')) or not .5<=data['f_stop']<=128
                    or not data['focus_m']>result['lens_mm']*.001):
                raise ValueError('Use focus_m beyond the focal length with f_stop in 0.5..128')
        basis(result)
    else:
        if not -89.99<elevation<89.99 or not math.isfinite(azimuth) or not 0<lens<=5000 or not .1<=ratio<=10:
            raise ValueError('Invalid angle, lens or aspect ratio')
        low,high=box
        aim=(low+high)*.5
        a,e=np.deg2rad([azimuth,elevation])
        direction=np.array([np.cos(a)*np.cos(e),np.sin(a)*np.cos(e),np.sin(e)])
        _,frame=basis(dict(eye_m=aim+direction,target_m=aim))
        corners=np.array(list(itertools.product(*zip(low,high))))
        x,y,z=((corners-aim)@frame).T
        # Fit all eight corners, with 8 percent frame margin and a near-plane margin.
        distance=max((np.maximum(abs(x),abs(y)/ratio)*lens/(18*.84)-z).max(),.13-z.min())
        result=dict(eye_m=(aim+distance*direction).tolist(),target_m=aim.tolist(),
                    sensor_mm=36.,lens_mm=lens,height_ratio=ratio)
    result.setdefault('azimuth_deg',-120.)
    result.setdefault('elevation_deg',36.)
    if (not all(math.isfinite(result[k]) for k in ('sensor_mm','lens_mm','height_ratio','azimuth_deg','elevation_deg'))
            or min(result['sensor_mm'],result['lens_mm'])<=0 or not .1<=result['height_ratio']<=10):
        raise ValueError('Invalid camera parameters')
    return result


def _floor(out,box,studio=None):
    lo,hi=box
    x,y,_=(lo+hi)*.5
    span=max(.1,float(np.linalg.norm(hi-lo)))
    z=lo[2]-span*1.e-5
    points=[[x+i*span*40,y+j*span*40,z] for i,j in [(-1,-1),(1,-1),(1,1),(-1,1)]]
    (out/'floor.bin').write_bytes(np.asarray(points,dtype='<f4').tobytes()+struct.pack('<6I',0,1,2,0,2,3))
    options=studio or {}
    rgb=options.get('floor_rgb',[.27,.285,.30])
    rough=options.get('roughness',.78)
    if (set(options)-{'floor_rgb','roughness'} or len(rgb)!=3 or
            not all(type(v) in (int,float) and 0<=v<=1 for v in [*rgb,rough])):
        raise ValueError('Use linear floor_rgb and roughness in 0..1')
    save(out/'context.json',dict(meshes=[dict(n=4,file='floor.bin',kind='studio',
                                             mat=dict(rgb=rgb,r=rough,m=0))]))


PRESETS = {
    'studio':dict(exposure=.89,fill=1.25,direct=6.4,sun_angle=8.,warmth=.15,sky=1.,haze=.0002,bloom=.03,grain=.02),
    'daylight':dict(exposure=.92,fill=1.05,direct=8.,sun_angle=2.,warmth=.38,cloud_cover=.28,sky=1.1,haze=.0005,bloom=.08,grain=.08),
    'dusk':dict(exposure=.79,fill=.8,direct=9.,sun_angle=2.5,warmth=1.,cloud_cover=.25,sky=.92,haze=.001,bloom=.14,grain=.10),
}


def _subsurface(look):
    slots = look.get('subsurface', {})
    if not isinstance(slots, dict):
        raise ValueError('subsurface maps material names to scattering properties')
    for name, spec in slots.items():
        if (not isinstance(name, str) or not name or not isinstance(spec, dict)
                or set(spec) != {'weight', 'mean_free_path_m', 'albedo'}):
            raise ValueError('subsurface requires weight, mean_free_path_m and albedo per material')
        rgb, mfp = spec['albedo'], spec['mean_free_path_m']
        if (type(mfp) not in (int, float) or not math.isfinite(mfp) or mfp <= 0
                or not isinstance(rgb, list) or len(rgb) != 3
                or not all(type(v) in (int, float) and 0 <= v <= 1 for v in [*rgb, spec['weight']])):
            raise ValueError('Use positive mean_free_path_m, RGB albedo and weight in 0..1')
        if look.get('materials', {}).get(name, {}).get('transmission', 0):
            raise ValueError('Cannot combine subsurface and transmission on '+name)
    return set(slots)


def trace(scene, folder, *, width=1920, spp=64, preset='studio', azimuth=-58., elevation=21.,
          lens=52., ratio=.625, shot=None, art=None, no_floor=False, prepare=False, adaptive=False,
          supersample=1):
    from ..api import render
    path,out=Path(scene).resolve(strict=True),Path(folder).resolve()
    if not 64<=width<=8192 or not 1<=spp<=4096:
        raise ValueError('Use width 64..8192, spp 1..4096')
    if type(supersample) is not int or supersample not in (1,2) or width*supersample>8192:
        raise ValueError('Use 1x or 2x sampling up to 8192 internal pixels')
    look={**PRESETS[preset],**(read(art) if art else {})}
    unbound = _subsurface(look)
    if adaptive:
        look.setdefault('adaptive',dict(min_spp=min(spp,max(16,spp//4)),relative_error=.035))
    if 'adaptive' in look:
        cfg=look['adaptive']
        if (not isinstance(cfg,dict) or set(cfg)!={'min_spp','relative_error'}
                or type(cfg['min_spp']) is not int or not 16<=cfg['min_spp']<=spp
                or type(cfg['relative_error']) not in (int,float) or not 1e-6<=cfg['relative_error']<=1):
            raise ValueError('adaptive requires min_spp in 16..spp and relative_error in 1e-6..1')
    before=fingerprint(path)
    warnings=set()
    low,high=np.full(3,np.inf),np.full(3,-np.inf)
    def probe(buf,i,pi,part,m,f,tri):
        np.minimum(low,tri.min((0,1)),out=low)
        np.maximum(high,tri.max((0,1)),out=high)
        if 'material' in part:
            material=buf.doc['materials'][part['material']]
            unbound.discard(material.get('name'))
            mapped=look.get('pbr',{}).get(material.get('name'),{}).get('asset')=='glb:uv0'
            if (material.get('alphaMode','OPAQUE')!='OPAQUE' or not mapped and (
                    'baseColorTexture' in material.get('pbrMetallicRoughness',{}) or
                    'normalTexture' in material or 'metallicRoughnessTexture' in material.get('pbrMetallicRoughness',{}))):
                warnings.add('Embedded maps and transparency need separate material mapping in this renderer.')
        if 'COLOR_0' in part['attributes']:
            warnings.add('Per-vertex colors are not imported by the path tracer.')
    read_glb(path,indexed=True,primitive=probe,retain=False)
    if unbound:
        raise ValueError('Unbound subsurface material: '+', '.join(sorted(unbound)))
    box=(low,high)
    view=camera(box,ratio,azimuth,elevation,lens,shot)
    if preset=='dusk' and not shot:
        view.update(azimuth_deg=-145.,elevation_deg=9.)
    if not 32<=round(width*view['height_ratio'])<=8192 or round(width*supersample*view['height_ratio'])>8192:
        raise ValueError('Adjust width or height ratio for height 32..8192')
    if 'output_width' in look and look['output_width']!=width:
        raise ValueError('Set resolution with --width only')
    if supersample>1:
        look['output_width']=width
    if np.linalg.norm(box[1]-box[0])>400:
        warnings.add('Check far depth and atmospheric effects on large sites.')
    if np.linalg.norm(box[1]-box[0])<.08:
        warnings.add('Very small model. Check renderer scale and camera near plane.')
    out.mkdir(parents=True,exist_ok=False)
    shutil.copyfile(path,out/'Plant.glb')
    if fingerprint(out/'Plant.glb')!=before:
        raise RuntimeError('Model changed during copy')
    if not no_floor and view['eye_m'][2]<=box[0][2]:
        warnings.add('Studio floor omitted because the camera is at or below the model base.')
        no_floor=True
    if not no_floor:
        _floor(out,box,look.get('studio_set'))
        view['context']='context.json'
    save(out/'shot.json',view)
    save(out/'art.json',look)
    result=dict(project=str(out),scene_sha256=before,shot=str(out/'shot.json'),preset=preset,
                bounds_m=[low.tolist(),high.tolist()],
                studio_floor=not no_floor, warnings=sorted(warnings),visual_review_required=True,
                reconstruction_verified=False,delivery_allowed=False,
                scope='Render only. Use reconstruct, accept and deliver for graded models.')
    if not prepare:
        job=render([str(out),'--series','frame','--width',str(width*supersample),'--spp',str(spp),'--rounds','1'])
        png=Path(job['folder'])/job['results'][0]['candidate']
        result.update(image=str(png),preview=str(png.with_name(png.stem+'-view.jpg')),
                      quality=str(png.with_name(png.stem+'-quality.json')),image_sha256=fingerprint(png))
        if 'adaptive' in look:
            result['sampling']=read(png.with_suffix('.json'))['sampling']
    return result
