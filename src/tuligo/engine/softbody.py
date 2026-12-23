"""Load and release a welded skin with the native XPBD solver (Z-up, metres)."""
import json
from pathlib import Path
import struct
import subprocess

import numpy as np

from .camera import read, save
from .forge import executable
from .fusion import _topology
from .glb import Buffer, read_glb

_DEFAULT = dict(dt_s=1/120, iterations=6, density_kg_m2=7.5, foundation_n_m3=6200.,
                damping_s=24., stretch_n_m=22., bend_n_m=1.2)


def _check(data, allowed):
    if not isinstance(data, dict) or set(data)-set(allowed):
        raise ValueError(f"Expected only {sorted(allowed)}")


def _positive(v):
    if type(v) not in (float, int) or not np.isfinite(v) or v <= 0:
        raise ValueError("Expected a positive finite coefficient or distance")
    return v


def _vector(v):
    a = np.asarray(v, float)
    if a.shape != (3,) or not np.isfinite(a).all():
        raise ValueError("Expected a finite XYZ triple")
    return a


def _unit(v):
    return v / _positive(float(np.linalg.norm(v)))


def _length(a):
    return np.linalg.norm(a, axis=1)


def _cross(x, f):
    p, q, r = x[f].transpose(1, 0, 2)
    return np.cross(q-p, r-p)


def _surface(scene, name):
    selected = []

    def visit(buf, i, pi, prim, transform, faces, tri):
        doc = buf.doc
        node = doc['nodes'][i]
        if node.get('name') != name:
            return
        if (not np.array_equal(transform, np.eye(4)) or 'indices' not in prim
                or sum(n.get('mesh') == node['mesh'] for n in doc['nodes']) != 1):
            raise ValueError("Bake transforms and instances and weld the target skin")
        attrs = prim['attributes']
        for key in ('POSITION', 'NORMAL', 'TANGENT'):
            if key == 'TANGENT' and key not in attrs:
                continue
            if key not in attrs or buf.array(attrs[key]).dtype != np.float32:
                raise ValueError("Expected floating point skin positions and normals")
            if sum(attrs[key] in p['attributes'].values()
                   for mesh in doc['meshes'] for p in mesh['primitives']) != 1:
                raise ValueError("Skin attributes must not be shared with other primitives")
        selected.append((Buffer(doc, bytearray(buf.blob), buf.offset), attrs, faces.astype(np.int64)))

    read_glb(scene, primitive=visit, retain=False)
    if len(selected) != 1:
        raise ValueError("Choose one named, single-primitive skin")
    buf, attrs, faces = selected[0]
    rest = buf.array(attrs['POSITION'])[:, [0, 2, 1]] * [1., -1., 1.]
    _topology(faces, len(rest), np.zeros(len(faces), int), [name])
    return buf, attrs, faces, rest


def _loads(rest, loads, steps):
    if not isinstance(loads, list) or not loads:
        raise ValueError("Provide at least one press or fold")
    mobile = np.zeros(len(rest))
    specs, guides, probes = [], [], []
    for load in loads:
        common = {'type', 'keys', 'influence_m', 'depth_m'}
        press = load['type'] == 'press'
        if press:
            _check(load, common | {'point_m', 'direction', 'radius_m'})
            start = _vector(load['point_m'])
            inward = _unit(_vector(load['direction']))
            q = rest-start
        elif load['type'] == 'fold':
            _check(load, common | {'from_m', 'to_m', 'inward', 'width_m', 'pinch', 'stiffness_n_m3'})
            start = _vector(load['from_m'])
            axis = _vector(load['to_m'])-start
            tangent = _unit(axis)
            inward = _vector(load['inward'])
            inward = _unit(inward-tangent*(inward@tangent))
            t = np.clip(((rest-start)@axis)/(axis@axis), 0, 1)
            q = rest-start-t[:, None]*axis
        else:
            raise ValueError("Use press or fold")
        keys = np.asarray(load['keys'], float)
        if (keys.ndim != 2 or keys.shape[1] != 2 or len(keys) < 2 or not np.isfinite(keys).all()
                or keys[0, 0] != 0 or keys[-1, 0] > steps or np.any(np.diff(keys[:, 0]) <= 0)
                or np.any((keys[:, 1] < 0) | (keys[:, 1] > 1))):
            raise ValueError("Use increasing [step, load] keys from step 0, load in [0,1]")
        curve = np.interp(np.arange(1, steps+1), *keys.T)
        spec = dict(type=load['type'], curve=curve.tolist())
        specs.append(spec)
        depth = _positive(load['depth_m'])
        radius = _positive(load['influence_m'])
        distance = _length(q)
        a = np.clip((1-distance/radius)/.37, 0, 1)
        mobile = np.maximum(mobile, a*a*(3-2*a))
        if press:
            spec.update(point_m=start.tolist(), direction=inward.tolist(),
                        radius_m=_positive(load['radius_m']), depth_m=depth)
            probe = distance.argmin()
            if distance[probe] >= min(radius, spec['radius_m']):
                raise ValueError("Press point misses the surface")
        else:
            # A material-space crease with two banks drawn towards its axis.
            width = _positive(load['width_m'])
            pinch = load.get('pinch', .2)
            if not 0 <= pinch <= 1:
                raise ValueError("pinch must be in [0,1]")
            across = np.cross(tangent, inward)
            s = q@across
            window = np.sin(np.pi*t)**.7 * np.exp(-.5*((q@inward)/(1.7*width))**2)
            profile = np.exp(-.5*(s/width)**2)
            spring = _positive(load.get('stiffness_n_m3', 700000.))*window*profile**.4
            ids = np.flatnonzero((spring > 1.e-5) & (a > 0))
            if not len(ids):
                raise ValueError("Fold misses the surface")
            delta = (depth*profile[:, None]*inward
                     - (pinch*s*profile**.39)[:, None]*across)*window[:, None]
            spec['count'] = len(ids)
            guides.append((ids, delta[ids], spring[ids]))
            probe = ids[spring[ids].argmax()]
        probes.append((int(probe), inward))
    return mobile, specs, guides, probes


def _solve(rest, faces, physics, steps, frames, loads):
    mobile, specs, guides, probes = _loads(rest, loads, steps)
    active = (mobile[faces] > 0).any(axis=1)
    ids, local = np.unique(faces[active], return_inverse=True)
    local = local.reshape(-1, 3)
    if len(ids) > 500000 or len(local) > 1200000 or len(ids)*len(frames) > 20000000:
        raise ValueError("Reduce the region of influence or number of output frames")
    weights = _length(_cross(rest[ids], local))/6
    area = np.bincount(local.ravel(), weights=weights.repeat(3))
    if not len(local) or np.any(weights <= 0):
        raise ValueError("Empty or degenerate simulation patch")
    header = dict(physics, nodes=len(ids), faces=len(local), steps=steps, frames=frames, loads=specs)
    particles = np.column_stack((rest[ids], area, mobile[ids]))
    data = [json.dumps(header, allow_nan=False).encode()+b'\n',
            particles.astype('<f8').tobytes(), local.astype('<u4').tobytes()]
    for indices, delta, spring in guides:
        j = np.searchsorted(ids, indices)
        data.append(np.column_stack((j, delta, area[j]*spring)).astype('<f8').tobytes())
    program, env = executable()
    result = subprocess.run([program, '--softbody'], input=b''.join(data), env=env,
                            capture_output=True, timeout=180)
    if result.returncode:
        raise ValueError(result.stderr.decode('utf8', 'replace')[-600:])
    samples = np.frombuffer(result.stdout, '<f8').reshape(len(frames), len(ids), 3)
    if not np.isfinite(samples).all():
        raise ValueError("Unstable simulation")
    return ids, samples, probes


def _normals(cross, faces, count):
    n = np.zeros((count, 3))
    np.add.at(n, faces.ravel(), cross.repeat(3, axis=0))
    lengths = _length(n)
    if np.any(lengths <= 0):
        raise ValueError("Degenerate vertex normal")
    return n / lengths[:, None]


def _shading(original, current, faces, passes):
    # Average only the *change* in normal, keeping the artist's rest field.
    # A closed oriented mesh has both directed half-edges for every edge.
    if not passes:
        return current
    delta = current-original
    changed = np.any(delta != 0, axis=1)
    patch = faces[changed[faces].any(axis=1)]
    src = patch.ravel()
    dst = patch[:, [1, 2, 0]].ravel()
    ids = np.flatnonzero(changed)
    count = np.bincount(src, minlength=len(delta))[ids, None]
    for _ in range(passes):
        total = np.zeros_like(delta)
        np.add.at(total, src, delta[dst])
        delta[ids] = .5*(delta[ids]+total[ids]/count)
    n = original[ids]+delta[ids]
    current[ids] = n / _length(n)[:, None]
    return current


def _write(buf, attrs, path, xyz, original, current, sources):
    # Transport the smooth shading frame with the geometric normals. This
    # keeps the original normal field and handedness outside the loaded area.
    k = np.cross(original, current)
    denom = 1 + (original*current).sum(axis=1, keepdims=True)
    if np.any(denom <= 1.e-8):
        raise ValueError("Inverted normal. Reduce the load.")
    for key, source in sources.items():
        target = buf.array(attrs[key])
        if key == 'POSITION':
            target[:] = xyz[:, [0, 2, 1]] * [1, 1, -1]
        else:
            v = source[:, [0, 2, 1]] * [1., -1., 1.]
            u = np.cross(k, v)
            moved = v + u + np.cross(k, u)/denom
            target[:, :3] = moved[:, [0, 2, 1]] * [1, 1, -1]
        acc = buf.doc['accessors'][attrs[key]]
        if 'min' in acc or 'max' in acc or key == 'POSITION':
            acc.update(min=target.min(axis=0).tolist(), max=target.max(axis=0).tolist())
    meta = json.dumps(buf.doc, ensure_ascii=False, separators=(',', ':')).encode()
    meta += b' ' * (-len(meta) % 4)
    binary = memoryview(buf.blob)[buf.offset:]
    with path.open('xb') as f:
        f.write(struct.pack('<4sIIII', b'glTF', 2, 28+len(meta)+len(binary), len(meta), 0x4e4f534a))
        f.write(meta)
        f.write(struct.pack('<I4s', len(binary), b'BIN\0'))
        f.write(binary)


def run(plan, folder):
    cfg = read(plan)
    _check(cfg, {'scene', 'part', 'steps', 'frames', 'loads', 'physics', 'normal_passes'})
    passes = cfg.get('normal_passes', 3)
    if type(passes) is not int or not 0 <= passes <= 12:
        raise ValueError("Use 0..12 normal_passes")
    base = Path.cwd() if isinstance(plan, dict) else Path(plan).resolve().parent
    scene = (base/cfg['scene']).resolve(strict=True)
    out = Path(folder).resolve()
    if out.exists():
        raise FileExistsError(out)
    steps = cfg['steps']
    frames = cfg.get('frames', [steps])
    _check(cfg.get('physics', {}), _DEFAULT)
    physics = {**_DEFAULT, **cfg.get('physics', {})}
    if (type(steps) is not int or not 1 <= steps <= 2400 or not frames
            or any(type(v) is not int or not 1 <= v <= steps for v in frames)
            or frames != sorted(set(frames)) or type(physics['iterations']) is not int
            or not 1 <= physics['iterations'] <= 32):
        raise ValueError("Use 1..2400 steps, increasing frames in 1..steps and 1..32 iterations")
    for val in physics.values():
        _positive(val)
    buf, attrs, faces, rest = _surface(scene, cfg['part'])
    ids, samples, probes = _solve(rest, faces, physics, steps, frames, cfg['loads'])
    sources = {key: buf.array(attrs[key]).copy() for key in ('POSITION','NORMAL','TANGENT') if key in attrs}
    initial = _cross(rest, faces)
    original = _normals(initial, faces, len(rest))
    initial_volume = float((initial*rest[faces[:, 0]]).sum()/6)
    if initial_volume <= 0:
        raise ValueError("Require an outward-oriented closed skin")
    stats = []
    for step, sample in zip(frames, samples):
        xyz = rest.copy()
        xyz[ids] = sample.astype('f4')
        cross = _cross(xyz, faces)
        area = _length(cross)
        cosine = (initial*cross).sum(axis=1)/(_length(initial)*np.maximum(area, 1.e-30))
        if np.any(cosine <= 0):
            raise ValueError(f"Face flipped or collapsed at step {step}. Reduce the load or widen its support.")
        volume = float((cross*xyz[faces[:, 0]]).sum()/6)
        path = out/f'frame-{step:04}.glb'
        stats.append(dict(step=step, scene=str(path), time_s=step*physics['dt_s'],
                          max_displacement_m=float(_length(xyz[ids]-rest[ids]).max()),
                          volume_change=(volume-initial_volume)/initial_volume,
                          min_area_ratio=float((area/_length(initial)).min()), min_normal_dot=float(cosine.min()),
                          inward_m=[float((xyz[j]-rest[j])@axis) for j, axis in probes]))
    out.mkdir(parents=True)
    save(out/'plan.json', dict(cfg, scene=str(scene), physics=physics, frames=frames, normal_passes=passes))
    for sample, stat in zip(samples, stats):
        xyz = rest.copy()
        xyz[ids] = sample.astype('f4')
        current = _normals(_cross(xyz, faces), faces, len(rest))
        current = _shading(original, current, faces, passes)
        _write(buf, attrs, Path(stat['scene']), xyz, original, current, sources)
    report = dict(part=cfg['part'], rest_volume_m3=initial_volume, patch_vertices=len(ids),
                  probe_vertices=[j for j, _ in probes], frames=stats)
    save(out/'softbody.json', report)
    return dict(project=str(out), report=str(out/'softbody.json'), frames=len(stats), scene=stats[-1]['scene'])
