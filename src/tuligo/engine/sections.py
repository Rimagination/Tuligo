"""Measure occupancy across a finite rectangular section of an assembly."""
import re

import numpy as np

from .glb import hit


def grid(nodes, rule):
    """Probe cell centres. The union allows a filled region to span multiple parts."""
    basis = np.asarray([rule[k] for k in ('u_m', 'v_m', 'depth_m')], float)
    origin = np.asarray(rule['origin_m'], float)
    cols, rows = rule['cells']
    expected = rule['expected']
    fraction = rule.get('min_fraction', 1.)
    if (basis.shape != (3, 3) or origin.shape != (3,) or not np.isfinite(basis).all()
            or not np.isfinite(origin).all() or np.linalg.matrix_rank(basis) != 3
            or any(type(n) is not int or n <= 0 for n in (cols, rows)) or cols*rows > 4096
            or not isinstance(expected, bool) or not 0 < fraction <= 1):
        raise ValueError('Use three independent finite XYZ spans, up to 4096 cells, '
                         'boolean expected and min_fraction in (0,1]')
    match = re.compile(rule['pattern']).fullmatch
    names = sorted(n for n in nodes if match(n))
    if not names:
        raise ValueError('No mesh matches section pattern ' + rule['pattern'])
    # Cull triangles outside the swept volume once, then test only the bounds
    # crossing each sample. Use the same finite segment semantics as ray.
    local = np.linalg.inv(basis)
    candidates = []
    for name in names:
        mesh = nodes[name][0]
        for begin in range(0,len(mesh),8192):
            tri = mesh[begin:begin+8192]
            coords = (tri-origin) @ local
            lo, hi = coords.min(1), coords.max(1)
            keep = ((hi >= -1e-8) & (lo <= 1+1e-8)).all(1)
            if keep.any():
                candidates.append((tri[keep], lo[keep, :2]-1e-8, hi[keep, :2]+1e-8))
    misses = []
    for j in range(rows):
        for i in range(cols):
            uv = [(i+.5)/cols, (j+.5)/rows]
            start = origin + uv @ basis[:2]
            found = False
            for tri, lower, upper in candidates:
                keep = ((lower <= uv) & (upper >= uv)).all(1)
                if keep.any() and hit(tri[keep], start, start+basis[2])[0] is not None:
                    found = True
                    break
            if found != expected:
                misses.append([i, j])
    total = cols * rows
    rate = (total-len(misses))/total
    return rate >= fraction, dict(names=names, samples=total, mismatches=len(misses),
                                  match_fraction=rate, failed_cells=misses,
                                  expected_hit=expected)
