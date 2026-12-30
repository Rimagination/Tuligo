"""Simulate an open rectangular cloth, flag or paper grid with Waterframe.

All vectors use metres, Z up. Frames include the initial pose. Wind and
kinematic attachments are sampled at frame times, then substepped in Rust.
"""
import json
import subprocess

import numpy as np

from .forge import executable


def simulate_sheet(grid, frames, *, fps=24, velocity=(0, 0, 0), wind=(0, 0, 0),
                   pins=(), targets=None, capsules=(), density=.13, stretch=4800.,
                   shear=1400., bend=4., drag=.74, tangential_drag=.012,
                   damping=.68, floor=0., friction=.48, gravity=9.81,
                   substeps=10, iterations=8, row_bend=None, column_bend=None,
                   initial_pose=None, wind_modes=None, stall_angle_deg=None):
    """Return float64 positions [frames, rows, columns, 3].

    grid is the initial stress-free shape. Wind [frames, rows, columns, 3]
    accepts a constant vector or a [frames, 3] sequence. pins are flat grid
    indices; their targets are [frames, pins, 3]. Each capsule is (endpoint A,
    endpoint B, radius) with static or [frames, 3] endpoints. Density is kg/m²,
    damping is s⁻¹ and stretch, shear and discrete curvature stiffness are N/m.
    Floor is the lowest permitted centreline height for unpinned particles.
    initial_pose can be a deformed copy of grid to start under load.
    wind_modes adds up to 64 world-space sine waves, each specified as
    (kx, ky, kz, omega, phase, vx, vy, vz) in radians/m, rad/s, rad and m/s.
    Phase at position p is dot(k,p) - omega*time + phase. stall_angle_deg
    (1..80) enables an approximate attached-flow lift and separation model
    in addition to the standard quadratic normal and tangential drag.
    Optional row_bend and column_bend are per-line stiffness multipliers
    for bending across a material line. For example column_bend[3] = .1
    softens a crease along column 3. End lines have no bending constraint.
    """
    rest = np.asarray(grid, dtype='<f8')
    if rest.ndim != 3 or rest.shape[2] != 3:
        raise ValueError('Expected a 3D grid of XYZ positions')
    rows, cols, _ = rest.shape
    n = rows * cols
    if (type(frames) is not int or not 2 <= frames <= 36000 or
            not 2 <= min(rows, cols) or max(rows, cols) > 2048 or
            n > 250000 or n * frames > 30000000):
        raise ValueError('Invalid grid or animation size')
    pins = list(pins)
    if (any(not isinstance(i, (int, np.integer)) or not 0 <= i < n for i in pins)
            or len(set(pins)) != len(pins)):
        raise ValueError('Invalid or duplicate pin')
    pins = [int(i) for i in pins]
    if targets is None:
        targets = rest.reshape(n, 3)[pins]
    air = np.asarray(wind, dtype='<f8')
    if air.shape == (frames, 3):
        air = air[:, None, None, :]
    caps = list(capsules)
    if len(caps) > 128:
        raise ValueError('Too many collision capsules')
    cfg = dict(frames=frames, rows=rows, cols=cols, fps=fps, pins=pins,
               radii=[float(r) for _, _, r in caps], density=density,
               stretch=stretch, shear=shear, bend=bend, drag=drag,
               tangential_drag=tangential_drag, gravity=gravity, damping=damping,
               floor=floor, friction=friction, substeps=substeps, iterations=iterations)
    for key, values, length in [('row_bend', row_bend, rows),
                                ('column_bend', column_bend, cols)]:
        if values is not None:
            factors = np.asarray(values, dtype=float)
            if factors.shape != (length,) or not ((1e-5 <= factors) & (factors <= 1e5)).all():
                raise ValueError(f"Invalid {key}")
            cfg[key] = factors.tolist()
    start = b''
    if initial_pose is not None:
        points = np.asarray(initial_pose, dtype='<f8')
        if points.shape != rest.shape or not np.isfinite(points).all():
            raise ValueError("Invalid initial sheet pose")
        cfg['initial_pose'] = True
        start = points.tobytes()
    if wind_modes is not None:
        modes = np.asarray(wind_modes, dtype=float)
        if (modes.ndim != 2 or modes.shape[1] != 8 or len(modes) > 64
                or not np.isfinite(modes).all()):
            raise ValueError("Expected up to 64 wind modes of length eight")
        cfg['wind_modes'] = modes.tolist()
    if stall_angle_deg is not None:
        if not 1 <= stall_angle_deg <= 80:
            raise ValueError("Invalid stall angle")
        cfg['stall_angle_deg'] = float(stall_angle_deg)
    header = (json.dumps(cfg, allow_nan=False) + '\n').encode()
    vel = np.broadcast_to(np.asarray(velocity, dtype='<f8'), rest.shape)
    pose = np.empty((frames, n + len(pins) + 2*len(caps), 3), '<f8')
    pose[:, :n].reshape(frames, rows, cols, 3)[:] = air
    pose[:, n:n+len(pins)] = targets
    for j, (a, b, _) in enumerate(caps):
        offset = n + len(pins) + 2*j
        pose[:, offset] = a
        pose[:, offset+1] = b
    if not all(np.isfinite(a).all() for a in (rest, vel, pose)):
        raise ValueError('Non-finite sheet state')
    binary, env = executable()
    payload = header + rest.tobytes() + vel.tobytes() + start + pose.tobytes()
    proc = subprocess.run([binary, '--sheet'], env=env, input=payload,
                          capture_output=True, timeout=180)
    if proc.returncode:
        raise ValueError(proc.stderr.decode('utf8', 'replace')[-600:])
    return np.frombuffer(proc.stdout, dtype='<f8').reshape(frames, rows, cols, 3)


def sheet_triangles(grid, *, back=False):
    """Triangulate a grid of positions or UVs with consistent front/back diagonals.

    Return [triangles, 3, channels] in the same order as arch_mesh.strip.
    For a thin double-sided object, pass the offset faces in the same grid
    order, using back=True for both the reverse geometry and its UVs.
    Flipping the grid itself would change the diagonal through each bent
    quad, which lets the back surface pierce the front along sharp folds.
    """
    g = np.asarray(grid)
    if g.ndim != 3 or min(g.shape[:2]) < 2 or g.shape[2] not in (2, 3):
        raise ValueError('Expected a grid of XYZ positions or UVs')
    a, b = g[:-1, :-1], g[:-1, 1:]
    c, d = g[1:, 1:], g[1:, :-1]
    vertices = (a, c, b, a, d, c) if back else (a, b, c, a, c, d)
    return np.stack(vertices, axis=2).reshape(-1, 3, g.shape[2])


def sheet_crossings(surface):
    """Find transverse self-intersections of a rectangular sheet at frame times.

    Pass [frames, rows, columns, 3] vertex positions. Returns a sparse mapping
    from zero-based frame indices to counts of piercing edge/triangle pairs.
    Uses the same diagonals as arch_mesh.strip. Shared vertices, grazing or
    coplanar contact and motion between frames are outside this diagnostic.
    """
    poses = np.asarray(surface, dtype=np.float64)
    if poses.ndim != 4 or poses.shape[-1] != 3 or min(poses.shape[1:3]) < 2:
        raise ValueError('Expected [frames, rows, columns, 3] sheet positions')
    rows, cols = poses.shape[1:3]
    grid = np.arange(rows*cols).reshape(rows, cols)
    a, b = grid[:-1, :-1].ravel(), grid[:-1, 1:].ravel()
    c, d = grid[1:, 1:].ravel(), grid[1:, :-1].ravel()
    triangles = np.stack([np.r_[a, a], np.r_[b, c], np.r_[c, d]], axis=1)
    edges = np.concatenate([np.stack([x.ravel(), y.ravel()], axis=1)
                            for x, y in ((grid[:, :-1], grid[:, 1:]),
                                         (grid[:-1], grid[1:]), (a, c))])

    def dot(x, y):
        return np.einsum('ij,ij->i', x, y)

    result = {}
    for frame, pose in enumerate(poses):
        points = pose.reshape(-1, 3)
        if not np.isfinite(points).all():
            raise ValueError('Non-finite sheet position')
        faces = points[triangles]
        low, high = faces.min(axis=1), faces.max(axis=1)
        axis = np.ptp(points, axis=0).argmax()
        order = np.argsort(low[:, axis])
        starts = low[order, axis]
        extent = (high[:, axis] - low[:, axis]).max()
        count = 0
        # Sweep projected intervals along the long axis and reject disjoint
        # bounding boxes before testing segments against non-adjacent faces.
        batch = max(1, 524288 // len(triangles))
        for start in range(0, len(edges), batch):
            part = edges[start:start+batch]
            ends = points[part]
            lower, upper = ends.min(axis=1), ends.max(axis=1)
            left = starts.searchsorted(lower[:, axis] - extent)
            right = starts.searchsorted(upper[:, axis], side='right')
            sizes = right - left
            i = np.repeat(np.arange(len(part)), sizes)
            j = order[np.arange(len(i)) + (right - sizes.cumsum())[i]]
            keep = ((lower[i] <= high[j]) & (upper[i] >= low[j])).all(axis=1)
            i, j = i[keep], j[keep]
            keep = (part[i, :, None] != triangles[j, None, :]).all(axis=(1, 2))
            if not keep.any():
                continue
            begin, end = ends[i[keep]].transpose(1, 0, 2)
            p, q, r = faces[j[keep]].transpose(1, 0, 2)
            ray, offset, u, v = end-begin, begin-p, q-p, r-p
            h, k = np.cross(ray, v), np.cross(offset, u)
            det = dot(u, h)
            scale = np.sqrt(dot(u, u)*dot(v, v)*dot(ray, ray))
            valid = np.abs(det) > 1.e-10*scale
            det = np.where(valid, det, 1.)
            x, y, t = dot(offset, h)/det, dot(ray, k)/det, dot(v, k)/det
            hits = valid & (x >= 0) & (y >= 0) & (x+y <= 1) & (t > 0) & (t < 1)
            count += int(hits.sum())
        if count:
            result[frame] = count
    return result
