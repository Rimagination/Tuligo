"""Timeline compiled to real GLB frames. FFmpeg only encodes the rendered pixels."""
from bisect import bisect_left
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import math
import shutil
import subprocess
import numpy as np
from PIL import Image, ImageFilter, ImageOps

from .camera import trace
from .iterate import iterate
from .preview import preview
from .quality import fingerprint

LOOKS={'Q1':(640,4),'Q2':(1280,32),'Q3':(1920,128),'Q4':(2560,512)}
CHECKS={
    'Q1':['构图、体量和遮挡'],
    'Q2':['边缘与穿插','贴图与异常光斑'],
    'Q3':['指定区域原尺寸裁切','材质、反射与色彩'],
    'Q4':['高光与微表面细节','同机位降噪前后细节保留'],
}


def blend(a,b,t):
    if isinstance(a,dict) and isinstance(b,dict) and a.keys()==b.keys():
        return {k:blend(v,b[k],t) for k,v in a.items()}
    if isinstance(a,list) and isinstance(b,list) and len(a)==len(b):
        return [blend(x,y,t) for x,y in zip(a,b)]
    if type(a) in (int,float) and type(b) in (int,float) and math.isfinite(a) and math.isfinite(b):
        return a if a==b else a*(1-t)+b*t
    raise ValueError('Keyframes must specify matching finite camera and transform channels')


def timeline(cfg, *, sample_frames=None):
    """Evaluate all poses or just the ordered frames needed for a shot study."""
    keys=cfg.get('keyframes')
    fps=cfg.get('fps')
    if not isinstance(keys,list) or len(keys)<2 or type(fps)!=int or not 1<=fps<=120:
        raise ValueError('Specify fps and two or more video keyframes')
    positions=[v.get('frame') for v in keys]
    if (any(type(i)!=int for i in positions) or positions[0]!=0 or positions[-1]>=100000 or
            any(x>=y for x,y in zip(positions,positions[1:]))):
        raise ValueError('Use increasing integer frames starting at zero')
    if sample_frames is not None:
        sample_frames=list(sample_frames)
        if (any(type(j)!=int or not 0<=j<=positions[-1] for j in sample_frames)
                or sample_frames!=sorted(set(sample_frames))):
            raise ValueError('Use unique, increasing sample frames inside the video')
    poses=[]
    segments={}
    for i,key in enumerate(keys):
        if set(key)-{'frame','azimuth','elevation','lens','nodes','look','pbr','curve','shot'}:
            raise ValueError('Unsupported keyframe channel')
        curve=key.get('curve','linear')
        if isinstance(curve,dict):
            if (i==len(keys)-1 or set(curve)!={'ease'} or not isinstance(curve['ease'],list)
                    or len(curve['ease'])!=2):
                raise ValueError('Specify outgoing ease as [ease_in,ease_out]')
            segments[i]=[positions[i+1]-positions[i],*curve['ease']]
        elif curve not in ('linear','smooth','cut'):
            raise ValueError('Use linear, smooth, cut or an ease pair')
        pose=dict(azimuth=key.get('azimuth',-58),elevation=key.get('elevation',21),
                  lens=key.get('lens',52),nodes=key.get('nodes',{}),look=key.get('look',{}),pbr=key.get('pbr',{}))
        if ('shot' in key)!=('shot' in keys[0]):
            raise ValueError('Specify a world shot on every keyframe or none')
        if 'shot' in key:
            fields={'eye_m','target_m','lens_mm','sensor_mm','focus_m','f_stop','azimuth_deg','elevation_deg','roll_deg'}
            if (not isinstance(key['shot'],dict) or set(key['shot'])-fields or
                    not {'eye_m','target_m'}<=key['shot'].keys() or {'azimuth','elevation','lens'}&key.keys()):
                raise ValueError('World shots require eye_m and target_m without orbit angles')
            pose['shot']=key['shot']
        blend(pose,pose,0.)
        poses.append(pose)
    weights={}
    if segments:
        from .forge import compile_native
        sampled=compile_native(segments=list(segments.values()))['segments']
        weights=dict(zip(segments,sampled,strict=True))
    frames=[]
    for i,(a,b) in enumerate(zip(positions,positions[1:])):
        curve=keys[i].get('curve','linear')
        indices=range(a,b) if sample_frames is None else sample_frames[
            bisect_left(sample_frames,a):bisect_left(sample_frames,b)]
        if not indices and curve!='cut':
            blend(poses[i],poses[i+1],0.)
        for j in indices:
            t=(j-a)/(b-a)
            if curve=='smooth':
                t=t*t*(3-2*t)
            elif i in weights:
                t=weights[i][j-a]
            frames.append(poses[i].copy() if curve=='cut' else blend(poses[i],poses[i+1],t))
    if sample_frames is None or (sample_frames and sample_frames[-1]==positions[-1]):
        frames.append(poses[-1])
    return frames


def settings(kind,cfg,brief):
    q=brief['production']['quality']
    width,spp=LOOKS[q]
    fields={'width','height','spp','crop','preset','renderer'}
    fields.update({'fps','keyframes','hold','temporal','shutter_deg'} if kind=='video' else {'azimuth','elevation','lens','shot'})
    if not isinstance(cfg,dict) or set(cfg)-fields:
        raise ValueError('Unknown '+kind+' settings')
    w=cfg.get('width',width)
    h=cfg.get('height',2*round(w*9/32))
    samples=cfg.get('spp',spp)
    if (any(type(x)!=int or x%2 or not 64<=x<=4096 for x in (w,h)) or
            type(samples)!=int or not 1<=samples<=4096):
        raise ValueError('Use even 64..4096 dimensions and 1..4096 spp')
    crop=cfg.get('crop')
    if crop is not None:
        if (len(crop)!=4 or any(type(x)!=int for x in crop)
                or not (0<=crop[0]<crop[2]<=w and 0<=crop[1]<crop[3]<=h)):
            raise ValueError('Invalid review crop in pixels')
    if q in ('Q3','Q4') and not crop:
        raise ValueError('Specify a critical review crop for '+q)
    if kind=='video':
        if not all(shutil.which(x) for x in ('ffprobe','ffmpeg')):
            raise ValueError('Video requires local ffmpeg and ffprobe')
        if type(cfg.get('hold',False))!=bool or type(cfg.get('temporal',False))!=bool:
            raise ValueError('hold and temporal must be booleans')
        if cfg.get('temporal') and any(k.get('curve')=='cut' for k in cfg['keyframes']):
            raise ValueError('Apply temporal filtering separately to each continuous shot')
        frames=timeline(cfg)
    else:
        frames=[dict(azimuth=cfg.get('azimuth',-58),elevation=cfg.get('elevation',21),
                     lens=cfg.get('lens',52),nodes={},look={},pbr={})]
    for pose in frames:
        if (not math.isfinite(pose['azimuth']) or not -89.99<pose['elevation']<89.99 or
                not 0<pose['lens']<=5000):
            raise ValueError('Invalid camera')
        if pose['nodes']:
            spec=brief['production']
            if spec['route']=='precision' or set(pose['nodes'])-set(spec['freedom']):
                raise ValueError('Only animate named, authorized creative nodes')
    if 'shot' in frames[0]:
        from .camera import camera
        for f in frames:
            f['shot']=camera(None,h/w,shot=f['shot'])
            if any(f['shot'][k]!=frames[0]['shot'][k] for k in ('azimuth_deg','elevation_deg')):
                raise ValueError('Use a fixed sun direction for a world sequence')
    if 'shutter_deg' in cfg:
        angle=cfg['shutter_deg']
        if ('shot' not in frames[0] or type(angle) not in (int,float) or not 0<angle<=360):
            raise ValueError('Camera shutter requires world shots and an angle in (0,360]')
        keys=cfg['keyframes']
        cuts={b['frame'] for a,b in zip(keys,keys[1:]) if a.get('curve')=='cut'}
        for i in range(len(frames)-1,0,-1):
            if i not in cuts:
                frames[i]['shot'].update(shutter_deg=angle,motion_from=frames[i-1]['shot'].copy())
    advanced=any('shot' in f or f['nodes'] or f['look'] or f['pbr'] or f['lens']!=52 for f in frames)
    requires_trace=advanced or q in ('Q3','Q4') or 'preset' in cfg or 'shot' in cfg
    backend=cfg.get('renderer','trace' if requires_trace or q!='Q1' else 'preview')
    if backend not in ('preview','trace') or (backend=='preview' and requires_trace):
        raise ValueError('Choose trace for animation controls, lighting or high quality')
    preset=cfg.get('preset','studio')
    if preset not in ('studio','daylight','dusk'):
        raise ValueError('Unknown lighting preset')
    if preset=='dusk' and (kind=='video' or 'azimuth' in cfg or 'elevation' in cfg):
        raise ValueError('Dusk locks the camera. Use studio or daylight for explicit angles.')
    shot=None
    if 'shot' in cfg:
        from .camera import camera
        if not isinstance(cfg['shot'],dict) or not cfg['shot'] or {'azimuth','elevation','lens'}&cfg.keys():
            raise ValueError('Specify an explicit shot or camera angles, never both')
        shot=camera(None,h/w,shot=cfg['shot'])
        if abs(shot['height_ratio']-h/w)>1e-8:
            raise ValueError('Locked shot aspect differs from target image')
    return dict(width=w,height=h,spp=samples,backend=backend,preset=preset,frames=frames,shot=shot)


def finish(image, out, style):
    # Non-photoreal render passes operate on fully rendered camera views.
    if style not in ('anime','cartoon','painted','lowpoly','stopmotion','stylized','clay','technical'):
        shutil.copyfile(image,out)
        return
    with Image.open(image) as src:
        im=src.convert('RGB')
    if style in ('clay','technical'):
        im=ImageOps.grayscale(im).convert('RGB')
    if style=='painted':
        im=im.filter(ImageFilter.ModeFilter(5)).filter(ImageFilter.SMOOTH)
    if style in ('anime','cartoon','lowpoly','painted'):
        steps={'anime':7,'lowpoly':12,'cartoon':18,'painted':22}[style]
        data=np.asarray(im,dtype=np.float32)
        data=np.round(data*(steps/255))*(255/steps)
        im=Image.fromarray(data.clip(0,255).astype('uint8'))
    if style in ('anime','technical'):
        edges=im.convert('L').filter(ImageFilter.FIND_EDGES).point(lambda x: min(255,x*2))
        im=Image.composite(Image.new('RGB',im.size,(23,35,51)),im,edges)
    if style in ('stopmotion','stylized'):
        from PIL import ImageEnhance
        im=ImageEnhance.Color(im).enhance(.83 if style=='stopmotion' else 1.25)
    im.save(out)


def probe(path,w,h,fps,count):
    cmd=['ffprobe','-v','error','-count_frames','-select_streams','v:0',
         '-show_entries','stream=width,height,nb_read_frames,avg_frame_rate,pix_fmt','-of','json',str(path)]
    record=json.loads(subprocess.check_output(cmd))['streams'][0]
    a,b=map(int,record['avg_frame_rate'].split('/'))
    if ((record['width'],record['height'],int(record['nb_read_frames']))!=(w,h,count) or
            a!=b*fps or record['pix_fmt']!='yuv420p'):
        raise ValueError('Encoded video differs from requested timeline')
    return record

def photographic_issues(brief,kind,proof):
    """Apply the same final-image limits as reconstruction to the actual hero still."""
    from .diagnose import frame_issues
    if (kind!='still' or brief['production']['quality']!='Q4'
            or brief['selected']['style'] not in ('photo','realistic','cinema')):
        return []
    return ['Q4 still: '+issue['code'] for issue in frame_issues(proof,{})]


def render(kind,cfg,scene,root,brief,art=None,previous=None,*,resident=True,
           gpu_edits=False,sobol=False,oidn_shared=None,adaptive_min=None):
    from .diagnose import frame_change,frame_metrics
    from .camera import read
    opts=settings(kind,cfg,brief)
    w,h,samples=opts['width'],opts['height'],opts['spp']
    movie=kind=='video'
    style=brief['selected']['style']
    frames=opts['frames']
    compare_raw=brief['production']['quality']=='Q4'
    if compare_raw:
        art={**(read(art) if art else {}),'review_raw':True}
    checkpoints={v['frame'] for v in cfg.get('keyframes',[])} if movie else {0}
    comparisons={}
    problems=[]
    reused=[]
    root.mkdir()
    world='shot' in frames[0]
    poses=[(f['azimuth'],f['elevation'],f['lens']) for f in frames]
    warnings=set()
    last_luma=None
    delta=[]
    images=[]
    def store(index, source):
        nonlocal last_luma
        pic=root/f'{index:06d}.png'
        if source!=pic:
            finish(source,pic,style)
        with Image.open(pic) as im:
            if im.size!=(w,h):
                raise ValueError('Unexpected frame resolution')
            small=np.asarray(im.convert('L').resize((64,64)),dtype=float)
            if small.min()==small.max():
                problems.append(f'No luminance variation in {kind} frame {index}')
            if last_luma is not None:
                delta.append(round(float(np.abs(small-last_luma).mean()),4))
            last_luma=small
            if cfg.get('crop') and index in checkpoints:
                im.crop(cfg['crop']).save(root/f'crop-{index:06d}.png')
        if index in checkpoints:
            proof={'display':frame_metrics(pic)}
            problems.extend(photographic_issues(brief,kind,proof['display']))
            if compare_raw:
                raw=source.with_name(source.stem+'-unfiltered.png')
                if not raw.is_file():
                    raise ValueError('Q4 requires a matching unfiltered render pass')
                for tag,src in [('before',raw),('after',source)]:
                    with Image.open(src) as im:
                        im.crop(cfg['crop']).save(root/f'{tag}-{index:06d}.png')
                proof.update(before=frame_metrics(raw),after=frame_metrics(source),
                             filter_change=frame_change(raw,source))
            comparisons[str(index)]=proof
        images.append(fingerprint(pic))
    def reusable(index):
        if previous is None or compare_raw:
            return False
        old=previous[1]
        return index<len(old) and frames[index]==old[index]

    i=0
    resident_frames=0
    execution=[]
    while i<len(frames):
        # Only raw, pre-encode frame files are reused. Re-encode the timeline,
        # recompute diagnostics and open a fresh review even for unchanged views.
        if reusable(i):
            pic=previous[0]/f'{i:06d}.png'
            shutil.copyfile(pic,root/pic.name)
            # The cached file already has the selected artistic treatment.
            store(i,root/pic.name)
            reused.append(i)
            i+=1
            continue
        a,e,lens=poses[i]
        end=i+1
        # A moving view above the studio floor has the same context. Split
        # below it so the ordinary per-camera floor policy remains in force.
        movable=resident and movie and opts['backend']=='trace' and e>=0
        while (end<len(frames) and end-i<48 and not reusable(end) and (not world or movable) and
               (poses[end]==poses[i] or movable and poses[end][1]>=0)):
            end+=1
        with TemporaryDirectory(prefix='tuligo-shot-') as work:
            temp=Path(work)
            if opts['backend']=='preview':
                img=temp/'preview.png'
                info=preview(scene,img,width=w,height=h,azimuth=a,elevation=e)
                for j in range(i,end):
                    store(j,img)
            else:
                kwargs=dict(azimuth=a,elevation=e,lens=lens,ratio=h/w,width=w,spp=samples,
                            art=art,preset=opts['preset'],shot=opts['shot'])
                patches=[{k:f[k] for k in ('nodes','look','pbr')} for f in frames[i:end]]
                path=poses[i:end] if len(set(poses[i:end]))>1 else None
                if world:
                    path=[f['shot'] for f in frames[i:end]]
                if path or compare_raw or sobol or oidn_shared or adaptive_min is not None or any(any(p.values()) for p in patches):
                    # Only rendered frames leave this temporary batch. Keep the original scene
                    # and the explicit revisions without serializing a complete GLB for each frame.
                    info=iterate(scene,{'frames':patches},temp/'edit',camera_path=path,frames_only=True,
                                 gpu_edits=gpu_edits,sobol=sobol,oidn_shared=oidn_shared,adaptive_min=adaptive_min,**kwargs)
                    resident_frames+=info['resident_frames']
                    if gpu_edits or sobol or oidn_shared or adaptive_min is not None:
                        for row in read(Path(info['report']))['frames']:
                            t=row['timing']
                            execution.append(dict(frame=i+row['index'],sampler=t.get('camera_sampler'),
                                mean_spp=t.get('sampling',{}).get('mean_spp',0 if t['retone'] else t['spp']),
                                gpu_vertices=t['edit'].get('gpu_vertices',0),
                                resident=t['edit']['resident'],retone=t['retone'],
                                denoise=t['reuse'].get('denoise'),to_png_s=t['to_png_s']))
                    for j in range(i,end):
                        store(j,Path(info['folder'])/f'{j-i:04d}.png')
                else:
                    info=trace(scene,temp/'shot',**kwargs)
                    for j in range(i,end):
                        store(j,Path(info['image']))
            warnings.update(info.get('warnings',[]))
        i=end
    result=dict(backend=opts['backend'],style=style,width=w,height=h,frame_sha256=images,reused_frames=reused,
                resident_frames=resident_frames,
                warnings=sorted(warnings),spp=samples if opts['backend']=='trace' else 1,
                mean_frame_differences=delta,frames=len(images),checkpoints=comparisons,blockers=problems)
    if execution:
        result['execution']=execution
    if movie:
        path=root/'clip.mp4'
        filters=['-vf','hqdn3d=0:0:2:1.5'] if cfg.get('temporal') else []
        cmd=['ffmpeg','-hide_banner','-loglevel','error','-nostdin','-n','-framerate',str(cfg['fps']),
             '-i',str(root/'%06d.png'),*filters,'-c:v','libx264','-crf','15','-pix_fmt','yuv420p','-movflags','+faststart',str(path)]
        subprocess.run(cmd,check=True)
        result['temporal']=bool(filters)
        result['stream']=probe(path,w,h,cfg['fps'],len(images))
        if len(set(images))==1 and cfg.get('hold') is not True:
            result['blockers'].append('Video contains only one distinct rendered frame')
    else:
        path=root/'000000.png'
    result.update(file=path.name,sha256=fingerprint(path))
    return result
