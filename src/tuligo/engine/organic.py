"""Parametric, closed skins. Attachment coordinates are independent of tessellation."""
from dataclasses import dataclass
import math

import numpy as np

from .glb import contacts


def _unit(v):
    n = np.linalg.norm(v, axis=-1, keepdims=True)
    if not np.isfinite(n).all() or (n < 1e-10).any():
        raise ValueError("Singular surface or frame. Check axis, width and section spacing.")
    return v / n


def _vector(value):
    a = np.asarray(value, dtype=float)
    if a.shape != (3,) or not np.isfinite(a).all():
        raise ValueError("Expected a finite XYZ triple")
    return a


def _times(x, v):
    return np.asarray(x)[..., None] * v


@dataclass
class Skin:
    grid: np.ndarray

    def triangles(self):
        # One shared vertex per pole. Flat-ended sweeps get a triangle fan.
        g = self.grid
        nxt = np.roll(g, -1, axis=1)
        a, b, c, d = g[:-1], nxt[:-1], nxt[1:], g[1:]
        faces = [np.stack(t, axis=-2).reshape(-1, 3, 3) for t in ((a, b, d), (b, c, d))]
        for ring in (g[0, ::-1], g[-1]):
            if not np.array_equal(ring[0], ring[1]):
                center = np.broadcast_to(ring.mean(0), ring.shape)
                faces.append(np.stack([center, ring, np.roll(ring, -1, axis=0)], axis=1))
        f = np.concatenate(faces)
        return f[(f[:, 0] != f[:, 1]).any(1) & (f[:, 1] != f[:, 2]).any(1)]

    def sample(self, uv):
        """Barycentric point on the actual emitted triangle and smooth tangent frame."""
        u, v = np.moveaxis(np.asarray(uv, float), -1, 0)
        if not np.isfinite([u, v]).all() or (v <= 0).any() or (v >= 1).any():
            raise ValueError("Expected a finite turn u and 0 < v < 1 away from poles")
        g = self.grid
        m, n = len(g) - 1, g.shape[1]
        x, y = (u % 1) * n, v * m
        j, i = np.floor(x).astype(int), np.floor(y).astype(int)
        s, t = x - j, y - i
        j %= n
        k = (j + 1) % n
        a, b, c, d = g[i, j], g[i, k], g[i+1, k], g[i+1, j]
        p = a + _times(s, b-a) + _times(t, d-a) + _times(np.maximum(s+t-1, 0), a+c-b-d)

        def tangent(row, col):
            dx = g[row, (col+1) % n] - g[row, (col-1) % n]
            dy = g[np.minimum(row+1, m), col] - g[np.maximum(row-1, 0), col]
            return np.stack([dx, dy], axis=-2)

        def mix(row):
            return ((1-s)[..., None, None]*tangent(row, j)
                    + s[..., None, None]*tangent(row, k))
        frame = (1-t)[..., None, None]*mix(i) + t[..., None, None]*mix(i+1)
        right, up = frame[..., 0, :], frame[..., 1, :]
        normal = _unit(np.cross(right, up))
        right = _unit(right)
        return p, np.stack([right, np.cross(normal, right), normal], axis=-2)


def _basis(axes, width):
    """Parallel transport the profile to avoid twist through bends."""
    start = _unit(_vector(width))
    frames = []
    for axis in axes:
        second = _unit(np.cross(axis, start))
        start = np.cross(second, axis)
        frames.append((start, second))
    return np.asarray(frames).transpose(1, 0, 2)


def _bspline(sections, steps):
    """Uniform cubic B-spline. At a pole, continue the spine evenly and radii oddly."""
    from ..modeling import _points
    controls = _points(sections, (5,), minimum=3).copy()
    if (controls[:, 3:] < 0).any() or (controls[1:-1, 3:] <= 0).any():
        raise ValueError("Expected positive interior control radii")
    ghosts = []
    for end, neighbor in ((0,1), (-1,-2)):
        p, q = controls[end], controls[neighbor]
        if (p[3] == 0) != (p[4] == 0):
            raise ValueError("A pole must have two zero radii")
        ghost = 2*p-q
        if p[3] == 0:
            # Preserve the end position while forcing zero axial slope at the tip.
            p[:3] = (3*p[:3]-q[:3])/2
            ghost[:3] = q[:3]
        ghosts.append(ghost)
    padded = np.vstack([ghosts[0], controls, ghosts[1]])
    t = np.arange(steps, dtype=float)/steps
    weights = np.stack([(1-t)**3, 4-6*t*t+3*t**3, 1+3*t+3*t*t-3*t**3, t**3], axis=1)/6
    windows = np.lib.stride_tricks.sliding_window_view(padded, 4, axis=0)
    rows = (weights @ windows.swapaxes(1,2)).reshape(-1,5)
    rows[0] = sections[0]
    return np.vstack([rows, sections[-1]])


def _rings(sections, steps, angle, axis, width, profile):
    from ..modeling import curve
    if profile == 'bspline':
        rows = _bspline(sections, steps)
    elif profile == 'interpolate':
        rows = curve(sections, steps)
    else:
        raise ValueError("Expected profile interpolate or bspline")
    if rows.shape[1] != 5 or (rows[:, 3:] < 0).any() or (rows[1:-1, 3:] <= 0).any():
        raise ValueError("Use [x,y,z,rx,ry] sections with positive interpolated interior radii")
    if any((r[3] == 0) != (r[4] == 0) for r in (rows[0], rows[-1])):
        raise ValueError("A pole must have two zero radii")
    spine = rows[:, :3]
    if axis == "path":
        # Transport the section frames over a full control interval. Differencing
        # adjacent samples alone can fold the inside of a rounded elbow.
        if profile == 'bspline':
            # Reflect the end intervals to avoid kinks one interval from the tips.
            ext = np.pad(spine, ((steps, steps), (0, 0)), mode='reflect', reflect_type='odd')
            tangent = ext[2*steps:]-ext[:-2*steps]
        else:
            ids = np.arange(len(spine))
            tangent = spine[np.minimum(ids+steps,len(spine)-1)]-spine[np.maximum(ids-steps,0)]
        a, b = _basis(_unit(tangent), width)
    else:
        direction = _unit(_vector(axis))
        if (np.diff(spine, axis=0) @ direction <= 0).any():
            raise ValueError("Sections must advance along the chosen axis")
        a, b = _basis([direction], width)
    return (spine[:, None] + (rows[:, 3:4]*a)[:, None]*np.sin(angle)[:, None]
            - (rows[:, 4:5]*b)[:, None]*np.cos(angle)[:, None])


def dependency(part):
    if part['kind'] == 'mirror':
        return part['params']['of']
    return part.get('attach', {}).get('parent')


def build(part, parents):
    """Construct a single skin. Ordered dependencies prevent cycles and stale attachments."""
    if 'array' in part:
        raise ValueError("Name each organic part independently")
    if part['kind'] == 'mirror':
        opts = part['params']
        if (set(opts) - {'of','axis','plane_m'} or opts['of'] not in parents
                or set(part) & {'origin','rotation_deg','attach'}):
            raise ValueError("Mirror an earlier skin about a world coordinate plane")
        axis = {'x':0, 'y':1, 'z':2}[opts.get('axis','x')]
        plane = float(opts.get('plane_m', 0))
        if not math.isfinite(plane):
            raise ValueError("Invalid mirror plane")
        # Reverse ring traversal to preserve the outward face orientation.
        grid = np.roll(parents[opts['of']].grid[:, ::-1], 1, axis=1)
        grid[..., axis] = 2*plane-grid[..., axis]
        return Skin(grid)
    skin = _construct(part, parents)
    if 'ground_m' in part['params']:
        ground = float(part['params']['ground_m'])
        if not math.isfinite(ground):
            raise ValueError("Invalid support height")
        skin.grid[...,2] += ground - skin.grid[...,2].min()
    return skin


def _construct(part, parents):
    kind, p = part['kind'], part['params']
    attach = part.get('attach')
    common = {'segments', 'steps'}
    if kind != 'patch':
        common.add('ground_m')
    allowed = {'organic': {'sections', 'axis', 'width', 'profile'}, 'oval': {'radii'},
               'patch': {'span_uv', 'thickness_m'}}
    if set(p) - common - allowed[kind]:
        raise ValueError(f"Unexpected {kind} parameters in {part['name']}")
    n, steps = p.get('segments', 48), p.get('steps', 6)
    count = len(p.get('sections', [])) if kind == 'organic' else 5
    if (type(n) != int or not 8 <= n <= 512 or type(steps) != int
            or not 1 <= steps <= 64 or count*steps*n > 250000):
        raise ValueError("Use 8..512 segments, 1..64 steps and at most 250000 samples")
    angle = np.arange(n)*math.tau/n
    yaw = math.radians(part.get('rotation_deg', 0))
    c, s = math.cos(yaw), math.sin(yaw)
    basis = np.array([[c,s,0],[-s,c,0],[0,0,1.]])
    origin = _vector(part.get('origin', [0,0,0]))
    if attach is not None:
        if (set(attach) - {'parent','uv','frame','offset_m','pin'} or 'origin' in part
                or attach['parent'] not in parents or np.shape(attach['uv']) != (2,)):
            raise ValueError("Attach to an earlier skin using uv, without an absolute origin")
        parent = parents[attach['parent']]
        origin, frame = parent.sample(attach['uv'])
        if attach.get('frame', 'normal') == 'normal':
            basis = basis @ frame
        elif attach['frame'] != 'world':
            raise ValueError("Attachment frame must be normal or world")
        origin = origin + float(attach.get('offset_m', 0))*frame[2] - _vector(attach.get('pin', [0,0,0])) @ basis
    if kind == 'organic':
        grid = _rings(p['sections'], steps, angle, p.get('axis', [0,0,1]),
                      p.get('width', [1,0,0]), p.get('profile','interpolate'))
    else:
        lat = np.linspace(-np.pi/2, np.pi/2, 4*steps+1)[:, None]
        radius = np.cos(lat)
        radius[[0,-1]] = 0.
        x, y = radius*np.sin(angle), -radius*np.cos(angle)
        z = np.broadcast_to(np.sin(lat), x.shape)
        if kind == 'oval':
            radii = _vector(p['radii'])
            if (radii <= 0).any():
                raise ValueError("Expected positive radii")
            grid = np.stack([x,y,z], axis=2)*radii
        else:
            if not attach or set(attach) != {'parent','uv'} or yaw:
                raise ValueError("A conforming patch requires only parent and uv, without rotation")
            span = np.asarray(p['span_uv'], float)
            h = float(p['thickness_m'])
            if span.shape != (2,) or (span <= 0).any() or span[0] >= 1 or not 0 < h < np.inf:
                raise ValueError("Invalid patch extent or thickness")
            uv = attach['uv'] + .5*span*np.stack([x,y], axis=2)
            pos, frames = parent.sample(uv)
            return Skin(pos + _times(.5*h*z, frames[:,:,2]))
    result = grid @ basis + origin
    if not np.isfinite(result).all():
        raise ValueError("Invalid organic placement")
    return Skin(result)


KINDS = ('organic','oval','patch','mirror')


def required_links(recipe):
    pairs = [(p['name'], p['attach']['parent']) for p in recipe['parts'] if 'attach' in p]
    pairs.extend((a,b) for a,b in recipe.get('contacts', []))
    pairs.extend(tuple(join['parts']) for join in recipe.get('soft_joins', []))
    return list(dict.fromkeys(pairs))


def touches(a, b):
    """Prune by the common bounding box, then test actual triangle contact."""
    lo = np.maximum(a.min((0,1)), b.min((0,1))) - 1e-8
    hi = np.minimum(a.max((0,1)), b.max((0,1))) + 1e-8
    if (lo > hi).any():
        return False

    def crop(t):
        return t[((t.max(1) >= lo) & (t.min(1) <= hi)).all(1)]

    a, b = crop(a), crop(b)
    if not len(a) or not len(b):
        return False
    if len(b) < len(a):
        a, b = b, a
    return bool(contacts(a, b, first=True))


def verify(nodes, pairs):
    result = []
    for a,b in pairs:
        if a == b or a not in nodes or b not in nodes:
            raise ValueError(f"Invalid contact pair {a}, {b}")
        if not touches(nodes[a][0], nodes[b][0]):
            raise ValueError(f"Detached surfaces: {a} and {b}")
        result.append([a,b])
    return result
