"""Reusable metre/Z-up components. Functions append to the active arch_mesh group."""
from contextlib import contextmanager
import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
import shutil

import numpy as np

from .engine import arch_mesh as mesh


def _points(values, columns, minimum=2):
    a = np.asarray(values, dtype=float)
    if a.ndim!=2 or a.shape[0]<minimum or a.shape[1] not in columns or not np.isfinite(a).all():
        raise ValueError(f'Expected at least {minimum} finite points with {columns} coordinates')
    return a


def _count(n, minimum=1):
    if type(n) is not int or not minimum<=n<=100000:
        raise ValueError(f'Expected a count from {minimum} to 100000')
    return n


def _positive(*values):
    if not all(math.isfinite(x) and x>0 for x in values):
        raise ValueError('Expected finite positive lengths')


def curve(points, subdivisions=8):
    """Interpolate control points using local cubic Hermite segments (Catmull-Rom)."""
    p = _points(points, (2,3,5))
    s = _count(subdivisions)
    if len(p)*s>1000000:
        raise ValueError('Too many curve samples')
    t = np.arange(s)[:,None]/s
    tangent = np.gradient(p,axis=0)
    parts = [(2*t**3-3*t*t+1)*a+(t**3-2*t*t+t)*da+(-2*t**3+3*t*t)*b+(t**3-t*t)*db
             for a,b,da,db in zip(p,p[1:],tangent,tangent[1:])]
    return np.vstack([*parts,p[-1]])


def _skin(material, rings, caps):
    grid = np.concatenate((rings, rings[:,:1]),axis=1)
    mesh.strip(material,grid)
    if caps:
        for loop in (grid[0,::-1],grid[-1]):
            center = np.broadcast_to(loop[:-1].mean(0),loop[1:].shape)
            mesh.add(material,np.stack([center,loop[:-1],loop[1:]],axis=1))


def surface(material, grid, subdivisions=1):
    """Bicubic interpolation of ordered XYZ rows. Normal follows columns cross rows."""
    g = np.asarray(grid,dtype=float)
    if g.ndim!=3 or g.shape[-1]!=3 or min(g.shape[:2])<2 or not np.isfinite(g).all():
        raise ValueError('Use at least 2x2 control points in XYZ')
    if g.shape[0]*g.shape[1]*_count(subdivisions)**2>2000000:
        raise ValueError('Reduce surface resolution')
    if subdivisions>1:
        g = np.array([curve(p,subdivisions) for p in g])
        g = np.stack([curve(p,subdivisions) for p in g.transpose(1,0,2)],axis=1)
    mesh.strip(material,g)


def relief(material, heights, size, depth, plane='xy'):
    """Open displaced panel, heights in [0,1]. XZ faces -Y. Size/depth in metres."""
    w,h = size
    _positive(w,h,depth)
    a = np.asarray(heights,float)
    if a.ndim!=2 or a.size>2000000 or min(a.shape)<2 or not ((a>=0)&(a<=1)).all():
        raise ValueError('Expected a rectangular 2D height map with values in [0,1]')
    x,y = np.meshgrid(np.linspace(-w/2,w/2,a.shape[1]),np.linspace(0,h,a.shape[0]))
    if plane not in ('xy','xz'):
        raise ValueError('Relief plane must be xy or xz')
    surface(material,np.stack([x,y,a*depth] if plane=='xy' else [x,-a*depth,y],axis=2))


def loft(material, sections, segments=64, subdivisions=1, caps=True):
    """Ascending [z,radius] or [z,center_x,center_y,rx,ry] sections."""
    p = _points(sections,(2,5))
    levels = curve(p,subdivisions)
    if len(levels)*_count(segments,3)>2000000:
        raise ValueError('Reduce loft resolution')
    if levels.shape[1]==2:
        z,xr = levels.T
        yr,x,y = xr,0,0
    else:
        z,x,y,xr,yr = levels.T
    if (np.diff(z)<=0).any() or min(xr.min(),yr.min())<=0:
        raise ValueError('Use increasing heights and positive radii, including interpolated sections')
    a = np.linspace(0,math.tau,segments,endpoint=False)[:,None]
    xyz = np.stack([x+np.cos(a)*xr,y+np.sin(a)*yr,np.broadcast_to(z,(segments,len(z)))],-1)
    _skin(material,xyz.transpose(1,0,2),caps)


def _unit(v):
    size = np.linalg.norm(v,axis=-1,keepdims=True)
    if (size<1.e-10).any():
        raise ValueError('Repeated points or reversing tangent')
    return v/size


def sweep(material, path, radius, segments=12, subdivisions=1, caps=True):
    """Transport a circular section along a 3D curve for pipes, relief lines and trim."""
    _positive(radius)
    p = curve(_points(path,(3,)),subdivisions)
    if len(p)*_count(segments,3)>2000000:
        raise ValueError('Reduce sweep resolution')
    d = _unit(np.diff(p,axis=0))
    tangents = _unit(np.vstack([d[0],d[:-1]+d[1:],d[-1]]))
    u = np.eye(3)[np.argmin(abs(d[0]))]
    rings = []
    a = np.linspace(0,math.tau,segments,endpoint=False)[:,None]
    for pos,t in zip(p,tangents):
        if abs(u@t)>.999999:
            u = np.eye(3)[np.argmin(abs(t))]
        u = _unit(u-t*(u@t))
        rings.append(pos+radius*(np.cos(a)*u+np.sin(a)*np.cross(t,u)))
    _skin(material,np.array(rings),caps)


def arc_points(radius, spacing, start_deg=0, end_deg=360):
    """XY post axes. Spacing is a maximum arc length in metres, angles are degrees."""
    _positive(radius,spacing)
    span = math.radians(end_deg-start_deg)
    if not 0<span<=math.tau or not math.isfinite(start_deg):
        raise ValueError('Use a positive arc of at most 360 degrees')
    count = _count(max(1, math.ceil(radius*span/spacing), math.ceil(span/(math.pi/2))))
    a = np.linspace(math.radians(start_deg),math.radians(end_deg),count+1)
    points = radius*np.stack([np.cos(a),np.sin(a)],1)
    if end_deg-start_deg==360:
        points[-1] = points[0]
    return points


def railing(material, radius, spacing, height, post_width=.08, rail_radius=.04,
            start_deg=0, end_deg=360, levels=(.5,1.)):
    _positive(height,post_width,rail_radius)
    points = arc_points(radius,spacing,start_deg,end_deg)
    if post_width>=np.linalg.norm(points[1]-points[0]):
        raise ValueError('Post spacing too small')
    for x,y in (points[:-1] if end_deg-start_deg==360 else points):
        mesh.box(material,x,y,height/2,post_width,post_width,height)
    for level in levels:
        if not 0<level<=1:
            raise ValueError('Rail levels are fractions of height in (0,1]')
        # Shared cross-sections at every bend, including the seam of a closed loop.
        angle = np.arange(8)*math.tau/8
        radial = points[:,None,:]/radius
        xy = points[:,None,:]+rail_radius*np.cos(angle)[None,:,None]*radial
        z = np.broadcast_to(level*height-rail_radius*np.sin(angle),xy.shape[:2])
        _skin(material,np.dstack((xy,z)),end_deg-start_deg!=360)


def placements(count=1, step=None, radius=None, start_deg=0, span_deg=360):
    """Local translation and Z rotation. Polar patterns omit the final angle."""
    _count(count)
    if radius is not None:
        _positive(radius)
        if step is not None or not 0<span_deg<=360:
            raise ValueError('Choose a linear step or a positive polar span')
        for i in range(count):
            a = math.radians(start_deg+span_deg*i/count)
            yield np.array([radius*math.cos(a),radius*math.sin(a),0.]),a
    else:
        v = np.array([0.,0.,0.] if step is None else step,dtype=float)
        if v.shape!=(3,) or not np.isfinite(v).all() or (count>1 and not v.any()):
            raise ValueError('Repeated placements need a finite nonzero XYZ step or radius')
        for i in range(count):
            yield v*i,0.


def _draw(kind,mat,params):
    if kind=='box':
        if set(params)!={'size'}:
            raise ValueError('box expects size [width,depth,height]')
        w,d,h = params['size']
        _positive(w,d,h)
        mesh.box(mat,0,0,h/2,w,d,h)
    elif kind in ('column','cylinder'):
        if set(params)-{'radius','height','segments'}:
            raise ValueError('Use radius, height and optional segments for '+kind)
        _positive(params['height'], params['radius'])
        loft(mat,[[0,params['radius']],[params['height'],params['radius']]],
             segments=params.get('segments',32))
    elif kind=='beam':
        _positive(params['width'],params.get('depth',params['width']))
        _unit(np.diff(_points([params['a'],params['b']],(3,)),axis=0))
        mesh.beam(mat,**params)
    else:
        shapes = {'loft':loft,'sweep':sweep,'railing':railing,'surface':surface,'relief':relief}
        if kind not in shapes:
            raise ValueError('Unknown component '+kind)
        shapes[kind](mat,**params)


def example():
    return dict(metres_per_unit=1,materials={'ceramic':{'color':[.07,.30,.36],'roughness':.25}},
                parts=[
                    dict(name='Plinth',kind='cylinder',material='Marble',params=dict(radius=2,height=.18,segments=96)),
                    dict(name='Body',kind='loft',material='ceramic',origin=[0,0,.18],
                         params=dict(sections=[[0,.62],[.38,.92],[1.15,.70],[1.55,.36],[1.85,.44]],subdivisions=6)),
                    dict(name='Pin',kind='column',material='WornBronze',origin=[0,0,.18],
                         array=dict(count=12,radius=1.34),params=dict(height=.42,radius=.08)),
                    dict(name='Guard',kind='railing',material='WroughtIron',origin=[0,0,.18],
                         params=dict(radius=1.85,spacing=.55,height=.68,start_deg=-60,end_deg=240)),
                    dict(name='Band',kind='sweep',material='WornBronze',origin=[0,0,.18],
                         params=dict(path=[[-.45,-.67,.68],[0,-.92,.48],[.45,-.67,.68]],radius=.035,subdivisions=8))
                ])


@contextmanager
def _scene():
    # Legacy mesh builders use module state. Never clear a caller's current project.
    keys = ['parts','info','palette','R','O','current']
    saved = {k:getattr(mesh,k) for k in keys if hasattr(mesh,k)}
    try:
        mesh.parts,mesh.info,mesh.palette = type(mesh.parts)(mesh.parts.default_factory),{},dict(mesh.palette)
        mesh.local()
        yield
    finally:
        for key in keys:
            if key in saved:
                setattr(mesh,key,saved[key])
            else:
                vars(mesh).pop(key,None)


def model(recipe, output):
    """Build a data-only assembly. No expressions, imports or code from the recipe."""
    from .engine import organic
    doc = recipe if isinstance(recipe,dict) else json.loads(Path(recipe).read_bytes())
    out = Path(output)
    if doc.get('metres_per_unit')!=1 or not doc.get('parts') or out.suffix.lower()!='.glb':
        raise ValueError('Use metres_per_unit 1, nonempty parts and a new .glb output')
    if out.exists():
        raise FileExistsError(out)
    with _scene():
        for name, spec in doc.get('materials',{}).items():
            c,r,m = spec['color'],spec.get('roughness',.65),spec.get('metallic',0)
            if len(c)!=3 or not all(0<=k<=1 for k in [*c,r,m]):
                raise ValueError('Expected linear RGB, roughness and metallic in [0,1]')
            mesh.paint(name,list(c),r,m)
        skins = {}
        for part in doc['parts']:
            unknown = set(part)-{'name','kind','material','source','state','array','origin','rotation_deg','params','attach'}
            if unknown:
                raise ValueError('Unknown component fields: '+', '.join(sorted(unknown)))
            name,kind,mat = part['name'],part['kind'],part['material']
            state = part.get('state','assumed')
            origin = np.asarray(part.get('origin',[0,0,0]),float)
            angle = math.radians(part.get('rotation_deg',0))
            if (origin.shape!=(3,) or not np.isfinite(origin).all() or not math.isfinite(angle)
                    or not isinstance(name,str) or not name.strip() or mat not in mesh.palette
                    or state not in ('assumed','documented','derived','conflict')):
                raise ValueError(f'Invalid placement, identity, material or evidence state for {name}')
            if state!='assumed' and not part.get('source','').strip():
                raise ValueError('Supply the basis for '+name)
            if kind in organic.KINDS:
                if name in mesh.info:
                    raise ValueError('Duplicate component '+name)
                skins[name] = organic.build(part, skins)
                mesh.local()
                mesh.group(name, kind, part.get('source','recipe / estimated'), state)
                mesh.add(mat, skins[name].triangles())
                continue
            if 'attach' in part:
                raise ValueError("Use attach on an organic, oval or patch component")
            mesh.local(angle)
            rotation = mesh.R
            for i,(offset,yaw) in enumerate(placements(**part.get('array',{}))):
                ident = name if 'array' not in part else f'{name}_{i+1:03}'
                if ident in mesh.info:
                    raise ValueError('Duplicate component '+ident)
                mesh.group(ident,kind,part.get('source','recipe / estimated'),state)
                mesh.local(angle+yaw,*(origin+offset@rotation))
                _draw(kind,mat,part['params'])
        out.parent.mkdir(parents=True,exist_ok=True)
        with TemporaryDirectory(dir=out.parent) as d:
            tmp = Path(d)/'assembly.glb'
            indexed = {}
            if 'fusion' in doc:
                from .engine import fusion
                indexed = fusion.prepare(doc,skins,mesh)
            finish = None
            if indexed or doc.get('soft_joins') or any('gradient' in m for m in doc.get('materials',{}).values()):
                from .engine.organic_finish import finish_skins
                from functools import partial
                finish = partial(finish_skins, doc, indexed=indexed)
            stats = mesh.export(tmp, smooth=skins, finish=finish, indexed=indexed)
            links = organic.required_links(doc)
            if indexed:
                nodes,stats['fusion'] = fusion.regions(tmp,doc['fusion'],audit=True)
                stats['contacts'] = fusion.contacts(nodes,links,stats['fusion'])
            elif links:
                from .engine.glb import read_glb
                nodes = read_glb(tmp)[0]
                stats['contacts'] = organic.verify(nodes, links)
            with tmp.open('rb') as src, out.open('xb') as dst:
                shutil.copyfileobj(src,dst)
        return dict(output=str(out.resolve()), **stats)
