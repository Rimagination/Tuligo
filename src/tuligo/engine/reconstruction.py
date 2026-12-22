"""Local reference measurements, fixed-camera comparison and evidence-bound review."""
import hashlib
import json
import re
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageOps

from .camera import read, save, basis, bounds, camera, trace
from .glb import read_glb
from .quality import fingerprint
from .regions import describe_regions, measure

FACETS = ('shape','structure','detail','materials','lighting')


def _photo(path):
    with Image.open(path) as image:
        return ImageOps.exif_transpose(image).convert('RGBA')


def _digest(data):
    return hashlib.sha256(json.dumps(data,sort_keys=True,allow_nan=False).encode()).hexdigest()


def _profile(mask):
    rows,cols=np.where(mask)
    if not len(rows):
        raise ValueError('Empty silhouette. Check your mask, camera or background threshold.')
    x,y,r,b=map(int,(cols.min(),rows.min(),cols.max()+1,rows.max()+1))
    # Half-open scanlines, measured from the top left. Missing rows remain empty.
    left=mask.argmax(1)
    right=mask.shape[1]-mask[:,::-1].argmax(1)
    present=mask.any(1)
    widths=np.where(present,right-left,0)
    sections=[dict(y=i,left=int(left[i]),right=int(right[i]),width_ratio=round(float(widths[i])/(r-x),5))
              for i in range(y,b) if present[i]]
    stride=max(1,(b-y)//40)
    # Change of slope over a fixed vertical interval; not a physical curvature.
    turns=[]
    for i in range(y+stride,b-stride):
        u,v,w=map(int,widths[[i-stride,i,i+stride]])
        if min(u,v,w)>0:
            turns.append((abs(u-2*v+w),i))
    peaks=[]
    for score,i in sorted(turns,reverse=True):
        if score and all(abs(i-k['y'])>stride for k in peaks):
            peaks.append(dict(y=i, width_change_px=score))
        if len(peaks)==8:
            break
    return dict(box_xyxy=[x,y,r,b],aspect=(r-x)/(b-y),area_px=int(mask.sum()),
                width_turns=peaks,step_px=stride,sections=sections)


ORIGINS = ('documented', 'concept', 'generated')


def reference(image, folder, *, mask=None, polygon=None, threshold=40, shot=None, source=None, origin=None):
    """Extract image-space constraints before a candidate model exists."""
    if origin is not None and origin not in ORIGINS:
        raise ValueError('Choose a reference origin from '+', '.join(ORIGINS))
    path=Path(image).resolve(strict=True)
    out=Path(folder).resolve()
    if not 0<threshold<=255:
        raise ValueError('threshold must be in 1..255')
    digest=fingerprint(path)
    photo=_photo(path)
    w,h=photo.size
    if mask and polygon:
        raise ValueError('Use either mask or polygon')
    if polygon:
        points=np.asarray(read(polygon),float)
        if (points.ndim!=2 or points.shape[1]!=2 or len(points)<3 or not np.isfinite(points).all()
                or (points<0).any() or (points>=[w,h]).any()):
            raise ValueError('Supply a JSON list of at least three [x,y] pixel positions inside the frame')
        data=Image.new('1',photo.size)
        ImageDraw.Draw(data).polygon(points.round().astype(int).ravel().tolist(),fill=1)
        fg=np.asarray(data)
        method='supplied polygon'
    elif mask:
        data=_photo(mask)
        if data.size!=photo.size:
            raise ValueError('Mask and EXIF-oriented reference must have identical dimensions')
        fg=np.asarray(data.convert('L'))>=128
        method='supplied white foreground'
    elif photo.getextrema()[3][0]<128:
        fg=np.asarray(photo.getchannel('A'))>=128
        method='alpha'
    else:
        rgb=np.asarray(photo.convert('RGB'))
        rim=np.concatenate([rgb[0],rgb[-1],rgb[:,0],rgb[:,-1]])
        bg=np.median(rim,axis=0)
        fg=np.max(np.abs(rgb.astype(np.float32)-bg.astype(np.float32)),axis=2)>=threshold
        method='estimated from border color'
    if fg.all():
        raise ValueError('No background in mask. Supply a white-on-black object mask.')
    profile=_profile(fg)
    view=camera(None,ratio=h/w,shot=shot) if shot else None
    if view and abs(view['height_ratio']*w-h)>.51:
        raise ValueError('Camera and image aspect ratios differ')
    out.mkdir(parents=True,exist_ok=False)
    Image.fromarray(fg).save(out/'mask.png')
    _board(out/'check.png',[('Reference',photo),('Foreground / verify before modeling',Image.fromarray(fg))])
    save(out/'profile.json',profile)
    if digest!=fingerprint(path):
        raise RuntimeError('Reference changed during analysis')
    info=dict(image=str(path),source=source or str(path),image_sha256=digest,size=[w,h],
              mask_sha256=fingerprint(out/'mask.png'),method=method,threshold=threshold,
              shot=view,scope='Pixel estimates only. Verify mask, pose, scale, occlusion and evidence before modeling.')
    if origin:
        info['origin']=origin
        if origin in ('concept','generated'):
            info['scope']='Art direction only. Never use as historical or survey evidence.'
    save(out/'reference.json',info)
    return dict(reference=str(out),mask=str(out/'mask.png'),board=str(out/'check.png'),method=method,profile=str(out/'profile.json'),
                box_xyxy=profile['box_xyxy'],width_turns=profile['width_turns'],scope=info['scope'])


def fit_frame(nodes, view, size, box):
    """Tight perspective fit by intersecting four frustum half-spaces.

    Fix orientation and focal length. Solve for camera translation only, using
    all vertices rather than stretching a silhouette to the measured bounds.
    """
    w,h=size
    x0,y0,x1,y1=box
    focal=w*view['lens_mm']/view['sensor_mm']
    lower=np.array([x0-w/2,h/2-y1])/focal
    upper=np.array([x1-w/2,h/2-y0])/focal
    _,frame=basis(view)
    target=np.array(view['target_m'],float)
    minimum,maximum=np.full(2,np.inf),np.full(2,-np.inf)
    near=np.inf
    for t,_ in nodes.values():
        for offset in range(0,len(t),32768):
            xyz=(t[offset:offset+32768].reshape(-1,3)-target)@frame
            near=min(near,xyz[:,2].min())
            minimum=np.minimum(minimum,(xyz[:,:2]-lower*xyz[:,2:]).min(0))
            maximum=np.maximum(maximum,(xyz[:,:2]-upper*xyz[:,2:]).max(0))
    distance=max(float(((maximum-minimum)/(upper-lower)).max()),.12-near)
    shift=(maximum+minimum-(upper+lower)*distance)/2
    target=target+frame[:,:2]@shift
    return dict(view,eye_m=(target-distance*frame[:,2]).tolist(),target_m=target.tolist())


def projection_nodes(nodes, projection):
    """A drawing may depict a specific assembly. Never filter the GLB or the 3D audit."""
    if projection is None:
        return nodes
    selected={k:v for k,v in nodes.items() if re.fullmatch(projection['include'],k)}
    if not selected:
        raise ValueError('Projection includes no components')
    return selected


def project(nodes, view, size):
    """Rasterize the union of projected triangles. Opaque, no studio floor or post."""
    w,h=size
    eye,frame=basis(view)
    focal=w*view['lens_mm']/view['sensor_mm']
    canvas=Image.new('1',(w,h))
    draw=ImageDraw.Draw(canvas)
    clipped=False
    snap=min(1e-3,max(w,h)*np.finfo(np.float32).eps)
    block=8192
    for triangles,_ in nodes.values():
        for start in range(0,len(triangles),block):
            xyz=(triangles[start:start+block]-eye)@frame
            if np.min(xyz[:,:,2])<=0:
                raise ValueError('Part of the scene is on or behind the eye. Use an exterior view or a subset GLB.')
            xy=xyz[:,:,:2]/xyz[:,:,2:]*[focal,-focal]+[w/2,h/2]
            if (xy<0).any() or (xy>=[w,h]).any():
                clipped=True
            if np.abs(xy).max()>1.e8:
                raise ValueError('Projection out of range. Move the camera away.')
            # GLB positions are float32. Do not drop exact grid stations into
            # the preceding pixel just because e.g. .3 became .300000012.
            nearest=np.rint(xy)
            xy=np.floor(np.where(np.abs(xy-nearest)<snap,nearest,xy)).astype(np.int32)
            visible=((xy.max(1)>=0)&(xy.min(1)<[w,h])).all(1)
            for points in xy[visible].reshape(-1,6).tolist():
                draw.polygon(points,fill=1)
    return np.asarray(canvas),clipped


def _signals(photo, mask):
    if not mask.any():
        return dict(unmeasured='No projected pixels in frame')
    rgb=np.asarray(photo.convert('RGB'),float)/255
    luma=rgb @ [.2126,.7152,.0722]
    values=luma[mask]
    edges=np.abs(np.diff(luma,axis=1))[mask[:,1:] & mask[:,:-1]]
    return dict(mean_rgb=rgb[mask].mean(0).round(4).tolist(),luminance=float(values.mean()),
                dark_fraction=float((values<.025).mean()),bright_fraction=float((values>.975).mean()),
                horizontal_detail=float(edges.mean()) if len(edges) else None)


def _board(path, tiles):
    w,h=tiles[0][1].size
    scale=min(1.,720/w,820/h)
    size=max(1,round(w*scale)),max(1,round(h*scale))
    # Narrow crops must still show the complete legend. Enlarge only the
    # inspection board, by an integer factor with no invented edge detail.
    zoom=max(1,min(6,round(225/size[0]),820//size[1]))
    size=(size[0]*zoom,size[1]*zoom)
    slot=max(232,size[0])
    board=Image.new('RGB',((slot+16)*len(tiles)+16,size[1]+68),'#172137')
    draw=ImageDraw.Draw(board)
    for i,(label,image) in enumerate(tiles):
        x=16+i*(slot+16)
        draw.text((x,17),label,fill='#e6eefb')
        resample=Image.Resampling.NEAREST if zoom>1 else Image.Resampling.LANCZOS
        board.paste(image.convert('RGB').resize(size,resample),(x+(slot-size[0])//2,43))
    board.save(path)


def load_reference(reference):
    ref=Path(reference)
    info=read(ref/'reference.json')
    if 'origin' in info and info['origin'] not in ORIGINS:
        raise ValueError('Unknown reference origin')
    if info['image_sha256']!=fingerprint(Path(info['image'])) or info['mask_sha256']!=fingerprint(ref/'mask.png'):
        raise ValueError('Reference or mask changed. Create a new reference folder.')
    photo=_photo(info['image'])
    fg=np.asarray(_photo(ref/'mask.png').convert('L'))>=128
    if photo.size!=tuple(info['size']) or fg.shape!=photo.size[::-1]:
        raise ValueError('Changed image dimensions')
    if not fg.any() or fg.all():
        raise ValueError('Invalid foreground mask')
    return info, photo, fg


def compare(scene, reference, folder, *, shot=None, previous=None, min_iou=None, fit=False, projection=None,
            azimuth=-58., elevation=21., lens=52., render=False, preset='studio', art=None,
            spp=32, no_floor=False, regions=None, feedback_policy=None):
    out,path=Path(folder).resolve(),Path(scene)
    info,photo,fg=load_reference(reference)
    model_hash=fingerprint(path)
    nodes,_=read_glb(path,indexed=projection is None)
    old=read(Path(previous)/'comparison.json') if previous else None
    if old and old.get('projection')!=projection:
        raise ValueError('Lock projection scope when comparing revisions')
    nodes=projection_nodes(nodes,projection)
    included=list(nodes)
    if old and old['reference_id']!=_digest(info):
        raise ValueError('Different reference. Cannot compare revisions.')
    w,h=photo.size
    if old and min_iou is None:
        min_iou=old['min_iou']
    prior=old.get('region_rules',[]) if old else []
    if regions is None:
        regions=prior
    elif not isinstance(regions,list):
        regions=read(regions)
    if old and regions!=prior:
        raise ValueError('Lock local tests when comparing revisions')
    describe_regions(fg,regions)
    if min_iou is not None and not 0<=min_iou<=1:
        raise ValueError('min-iou must be in [0,1]')
    fixed=shot or (old['shot'] if old else info['shot'])
    view=camera(bounds(nodes),h/w,azimuth,elevation,lens,fixed)
    if fit:
        if fixed:
            raise ValueError('Fit only the first view without a fixed camera')
        view=fit_frame(nodes,view,(w,h),_profile(fg)['box_xyxy'])
    if abs(view['height_ratio']*w-h)>.51:
        raise ValueError('Reference and camera aspect ratios differ')
    if old and (view!=old['shot'] or min_iou!=old['min_iou']):
        raise ValueError('Lock camera and threshold when comparing revisions')
    projected,clipped=project(nodes,view,(w,h))
    del nodes
    profile=_profile(projected) if projected.any() else dict(area_px=0,box_xyxy=None,sections=[])
    overlap=fg & projected
    iou,local=measure(fg,projected,regions)
    missing,excess=fg & ~projected, projected & ~fg
    diff=np.zeros((h,w,3),dtype=np.uint8)
    diff[:]=[24,34,49]
    diff[overlap]=[182,199,214]
    diff[missing]=[255,138,60]
    diff[excess]=[25,194,195]
    worst=[]
    for begin in range(0,h,max(1,h//20)):
        end=min(h,begin+max(1,h//20))
        a,b=int(missing[begin:end].sum()),int(excess[begin:end].sum())
        if a+b:
            worst.append(dict(rows=[begin,end],missing_px=a,excess_px=b))
    worst.sort(key=lambda r:r['missing_px']+r['excess_px'],reverse=True)
    actions=[]
    if not fixed or (old and old['pose']!='supplied'):
        actions.append('Verify estimated viewpoint against independent landmarks before interpreting differences.')
    if info['method'].startswith('estimated'):
        actions.append('Inspect estimated mask. Use an explicit mask for cluttered backgrounds.')
    if clipped:
        actions.append('Model extends outside frame. Check camera, crop and dimensions.')
    if worst:
        actions.append('Inspect silhouette in the listed pixel rows. Orange is missing; teal is excess.')
    out.mkdir(parents=True,exist_ok=False)
    save(out/'shot.json',view)
    save(out/'profile.json',profile)
    Image.fromarray(projected).save(out/'silhouette.png')
    delta=Image.fromarray(diff)
    delta.save(out/'difference.png')
    tiles=[('Reference',photo)]
    stats={}
    if render:
        render_view = trace
        options = {}
        if feedback_policy is not None:
            from .improve import feedback
            render_view = feedback
            options['policy'] = feedback_policy
        job=render_view(path,out/'trace',width=w,spp=spp,shot=view,preset=preset,art=art,
                        no_floor=no_floor,**options)
        if job['scene_sha256']!=model_hash:
            raise ValueError('Model changed before rendering')
        candidate=_photo(job['image'])
        if candidate.size!=photo.size:
            raise ValueError('Rendered dimensions differ from reference')
        stats=dict(reference=_signals(photo,fg),render=_signals(candidate,projected),
                   image_sha256=job['image_sha256'],warnings=job['warnings'])
        tiles.append(('Path traced candidate',candidate))
    else:
        tiles.append(('Projected geometry',Image.fromarray(projected)))
    tiles.append(('Orange = missing   Teal = excess',delta))
    _board(out/'comparison.png',tiles)
    for index,(rule,row) in enumerate(zip(regions,local),1):
        board=out/f'region-{index}.png'
        _board(board,[(label,im.crop(tuple(rule['box_xyxy']))) for label,im in tiles])
        row.update(board=board.name,board_sha256=fingerprint(board))
        if row['failed']:
            actions.append(f"Inspect {row['id']} in {board.name}. Failed {', '.join(row['failed'])}.")
    if fingerprint(path)!=model_hash:
        raise RuntimeError('Model changed during projection')
    failed=min_iou is not None and iou<min_iou
    if failed:
        actions.append('Silhouette below required IoU. Revise geometry or verify camera calibration.')
    failed=failed or not projected.any() or any(row['failed'] for row in local)
    if old and iou<old['iou']:
        actions.append('Silhouette regressed against the previous revision.')
    record=dict(scene_sha256=model_hash,reference_id=_digest(info),shot=view,clipped=clipped,
                pose=old['pose'] if old else ('supplied' if fixed else 'fit' if fit else 'estimated'),
                mask_method=info['method'],iou=iou,min_iou=min_iou,threshold_failed=failed,
                iou_delta=iou-old['iou'] if old else None,previous_scene=old['scene_sha256'] if old else None,
                region_rules=regions,regions=local,worst_bands=worst[:5],appearance=stats,actions=actions,board_sha256=fingerprint(out/'comparison.png'),
                scope='Projected silhouette only. Pixel and color statistics do not verify structure, materials or physical scale.')
    if projection:
        record.update(projection=projection,projected_nodes=included,
                      scope='Silhouette of the named components only. Render and geometry checks use the entire model.')
    save(out/'comparison.json',record)
    save(out/'notes.json',dict(comparison_id=_digest(record),facets={k:dict(status='pending',note='') for k in FACETS}))
    return dict(folder=str(out),board=str(out/'comparison.png'),notes=str(out/'notes.json'),visual_review_required=True,
                iou=iou,iou_delta=record['iou_delta'],regions=local,threshold_failed=failed,actions=actions,scope=record['scope'])


def review(folder, notes):
    """Evaluate explicit observations only, keeping the original comparison immutable."""
    root=Path(folder)
    record=read(root/'comparison.json')
    data=read(notes)
    if (data['comparison_id']!=_digest(record) or
            record['board_sha256']!=fingerprint(root/'comparison.png')):
        raise ValueError('Review and comparison evidence do not match')
    for i,row in enumerate(record.get('regions',[]),1):
        if row['board_sha256']!=fingerprint(root/f'region-{i}.png'):
            raise ValueError('Local comparison changed')
    if record['appearance'] and record['appearance']['image_sha256']!=fingerprint(root/'trace/rounds/frame1.png'):
        raise ValueError('Rendered image changed')
    todo=[]
    if record['threshold_failed']:
        todo.append(dict(facet='shape',note='Required global or local shape tolerance not met'))
    for facet in FACETS:
        review=data['facets'][facet]
        status=review['status']
        if status not in ('pending','pass','revise') or (status!='pending' and not review['note'].strip()):
            raise ValueError('Supply pending, pass or revise and a concrete observation for '+facet)
        if status!='pass':
            todo.append(dict(facet=facet,note=review['note'] or 'Observation required'))
    if not record['appearance']:
        todo.append(dict(facet='render',note='Repeat compare with --render to inspect actual materials and light'))
    decision=dict(comparison_id=data['comparison_id'],scene_sha256=record['scene_sha256'],
                  review_required=bool(todo),actions=todo,facets=data['facets'],
                  scope='Recorded local reviewer observations and optional IoU requirement only')
    return decision


def critique(folder, notes, report):
    decision=review(folder,notes)
    save(Path(report),decision)
    return decision
