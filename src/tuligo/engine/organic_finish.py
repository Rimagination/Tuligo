"""Optional contact shading and linear-light colour ramps for indexed skins."""
from io import BytesIO

import numpy as np
from PIL import Image

from .organic import _unit, _vector


def _blend(a, b, radius):
    # Smooth only the contact neighbourhood. Use original normals on both sides
    # so a chain of joins cannot propagate a change across the entire model.
    x, nx, dx = a
    y, ny, dy = b
    lo = np.maximum(x.min(0), y.min(0)) - radius
    hi = np.minimum(x.max(0), y.max(0)) + radius
    ix = np.flatnonzero(((x >= lo) & (x <= hi)).all(1))
    iy = np.flatnonzero(((y >= lo) & (y <= hi)).all(1))
    if not len(ix) or not len(iy):
        return
    # Compact radial kernel. Ignore opposing back faces on thin shells.
    for i in range(0, len(ix), 512):
        u = ix[i:i+512]
        for j in range(0, len(iy), 512):
            v = iy[j:j+512]
            p, q = x[u], y[v]
            if (np.maximum(p.min(0)-q.max(0), q.min(0)-p.max(0)) >= radius).any():
                continue
            d2 = (p*p).sum(1)[:,None]+(q*q).sum(1)-2*np.einsum('ik,jk->ij',p,q)
            r, s = np.nonzero(d2 < radius**2)
            if not len(r):
                continue
            w = (1-np.maximum(0,d2[r,s])/radius**2)**3
            r, s = u[r], v[s]
            w *= np.clip(1+2*(nx[r]*ny[s]).sum(1), 0, 1)
            for ids, normals, acc in ((r,ny[s],dx), (s,nx[r],dy)):
                np.add.at(acc[:,:3], ids, w[:,None]*normals)
                np.add.at(acc[:,3], ids, w)
                np.maximum.at(acc[:,4], ids, w)


def _texture(doc, buf, pixels):
    stream = BytesIO()
    Image.fromarray(pixels).save(stream, format='PNG')
    data = stream.getvalue()
    doc['bufferViews'].append(dict(buffer=0, byteOffset=len(buf), byteLength=len(data)))
    buf.extend(data)
    buf.extend(bytes(-len(buf) % 4))
    doc.setdefault('images', []).append(dict(bufferView=len(doc['bufferViews'])-1,mimeType='image/png'))
    doc.setdefault('textures', []).append(dict(source=len(doc['images'])-1))
    return dict(index=len(doc['textures'])-1)


def _ramp(doc, buf, material, spec, accent=None):
    if set(spec) != {'from_m', 'to_m', 'color'}:
        raise ValueError('Use gradient from_m, to_m and color')
    origin, end, color = map(_vector, (spec['from_m'], spec['to_m'], spec['color']))
    axis = end-origin
    if axis@axis < 1.e-12 or (color < 0).any() or (color > 1).any():
        raise ValueError('Invalid gradient axis or colour')
    pbr = material['pbrMetallicRoughness']
    t = np.linspace(0, 1, 256)[:,None]
    t = t*t*(3-2*t)
    rgb = (1-t)*pbr['baseColorFactor'][:3]+t*color
    rgb = rgb[None]
    if accent is not None:
        accent = _vector(accent)
        if (accent<0).any() or (accent>1).any():
            raise ValueError("Invalid accent colour")
        w = t[::4,None]/t[-4]
        rgb = rgb*(1-w)+w*accent
    srgb = np.where(rgb <= .0031308, 12.92*rgb, 1.055*rgb**(1/2.4)-.055)
    mr = [1.,pbr['roughnessFactor'],pbr['metallicFactor']]
    pbr.update(baseColorFactor=[1.]*4, roughnessFactor=1., metallicFactor=1.,
               baseColorTexture=_texture(doc,buf,np.rint(srgb*255).astype('u1')),
               metallicRoughnessTexture=_texture(doc,buf,np.rint(np.array([[mr]])*255).astype('u1')))
    material['normalTexture'] = _texture(doc,buf,np.array([[[128,128,255]]],dtype='u1'))
    return origin, axis/(axis@axis)


def _pigment(spec, net):
    """Paint on the welded graph, so close but separated fingers do not exchange dye."""
    config = spec['tint']
    weights = config['weights']
    accent = config.get('accent_parts',[])
    if (set(config)-{'color','weights','accent','accent_parts','passes'}
            or (set(weights)|set(accent))-set(spec['parts'])
            or bool(accent) != ('accent' in config)):
        raise ValueError("Invalid fusion tint or unknown skin")
    uv = np.zeros((len(net.xyz),2))
    for i,name in enumerate(spec['parts']):
        at = net.labels==i
        w = weights.get(name,0.)
        if isinstance(w,dict):
            if set(w)-{'from_m','to_m','start','end'}:
                raise ValueError("Unknown tint ramp key")
            a,b = _vector(w['from_m']), _vector(w['to_m'])
            delta = b-a
            if delta@delta<1e-12:
                raise ValueError("Tint needs two distinct endpoints")
            t = np.clip((net.xyz[at]-a)@delta/(delta@delta),0,1)
            w = (1-t)*w.get('start',0)+t*w.get('end',1)
        uv[at,0] = w
        uv[at,1] = float(name in accent)
    steps = config.get('passes',6)
    if type(steps)!=int or not 0<=steps<=64 or not ((uv>=0)&(uv<=1)).all():
        raise ValueError("Use 0..64 smoothing passes and tint weights in [0,1]")
    u,v = net.faces.ravel(),net.faces[:,[1,2,0]].ravel()
    degree = np.bincount(u)
    for _ in range(steps):
        for k in range(2):
            uv[:,k] = .5*(uv[:,k]+np.bincount(u,weights=uv[v,k])/degree)
    scale = np.array([256,64 if accent else 1])
    return (.5+uv*(scale-1))/scale


def finish_skins(recipe, doc, buf, store, *, indexed=None):
    """Operate on the exporter's shared vertices, without moving any geometry."""
    def array(index):
        acc = doc['accessors'][index]
        offset = doc['bufferViews'][acc['bufferView']]['byteOffset']
        return np.frombuffer(buf,'<f4',3*acc['count'],offset).reshape(-1,3)

    surfaces, attrs, ramps, paint = {}, {}, {}, {}
    fusion = recipe.get('fusion',{})
    if 'tint' in fusion:
        root = fusion['parts'][0]
        tint = fusion['tint']
        key = next(p['material'] for p in recipe['parts'] if p['name']==root)
        if any(p['material']==key and p['name'] not in fusion['parts'] for p in recipe['parts']):
            raise ValueError("Use a separate material for tinted fusion")
        mat = next(m for m in doc['materials'] if m['name']==key)
        _ramp(doc,buf,mat,dict(from_m=[0,0,0],to_m=[0,0,1],color=tint['color']),tint.get('accent'))
        paint[root] = _pigment(fusion,indexed[root])
    for mat in doc['materials']:
        settings = recipe.get('materials',{}).get(mat['name'],{})
        if 'gradient' in settings:
            if 'baseColorTexture' in mat['pbrMetallicRoughness']:
                raise ValueError("Choose either fused tint or material gradient")
            ramps[mat['name']] = _ramp(doc,buf,mat,settings['gradient'])
    for node in doc['nodes']:
        for primitive in doc['meshes'][node['mesh']]['primitives']:
            key = doc['materials'][primitive['material']]['name']
            if not primitive.get('extras',{}).get('tuligo_smooth'):
                if key in ramps:
                    raise ValueError('Gradient materials require organic skins')
                continue
            name = node['name']
            a = primitive['attributes']
            attrs[name] = a, key
            pos = array(a['POSITION']).astype(float)
            normals = array(a['NORMAL']).astype(float)
            surfaces[name] = pos, normals, np.zeros((len(pos),5))

    for join in recipe.get('soft_joins', []):
        if set(join) != {'parts','radius_m'} or len(join['parts']) != 2:
            raise ValueError('Expected two soft join parts and radius_m')
        a,b = join['parts']
        radius = float(join['radius_m'])
        if a == b or a not in surfaces or b not in surfaces or not 0 < radius < np.inf:
            raise ValueError('Invalid soft join')
        _blend(surfaces[a], surfaces[b], radius)

    for name,(pos,n,acc) in surfaces.items():
        a, key = attrs[name]
        weight = acc[:,4:5]/np.maximum(acc[:,3:4],1e-12)
        n = _unit(n+weight*acc[:,:3])
        encoded = n.astype('<f4')
        array(a['NORMAL'])[:] = encoded
        doc['accessors'][a['NORMAL']].update(min=encoded.min(0).tolist(),max=encoded.max(0).tolist())
        if key in ramps or name in paint:
            if name in paint:
                uv,axis = paint[name],np.array([1.,0.,0.])
            else:
                origin, axis = ramps[key]
                # Convert exported glTF coordinates back to the recipe's Z-up space.
                t = np.clip((pos[:,[0,2,1]]*[1,-1,1]-origin)@axis, 0, 1)
                uv = np.column_stack([(.5+255*t)/256, np.full_like(t,.5)])
            a['TEXCOORD_0'] = store(uv.astype('<f4'), True)
            direction = axis[[0,2,1]]*[1,1,-1]
            tangent = direction - n*(n@direction)[:,None]
            singular = np.linalg.norm(tangent,axis=1) < 1e-8
            fallback = np.eye(3)[np.argmin(abs(n[singular]),axis=1)]
            tangent[singular] = np.cross(n[singular],fallback)
            a['TANGENT'] = store(np.column_stack([_unit(tangent),np.ones(len(n))]).astype('<f4'), True)
