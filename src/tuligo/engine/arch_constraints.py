"""Mathematical bounds for the existing exterior template, not building codes."""
from math import isfinite


from .diagnostics import DesignError


def limits(q):
    w, l, nx, ny = (q[k] for k in ('width', 'length', 'nx', 'ny'))
    d = q['diameter']
    pitch_factor = 1.41 if q['order'] == 'ionic' else 1.19
    # Radius of the square capital plus the clearance used by the mesh builder.
    edge_factor = .593
    lo = edge_factor * d
    hi = min((w - (nx-1)*pitch_factor*d)/2, (l - (ny-1)*pitch_factor*d)/2)
    max_diameter = min(w/(2*edge_factor+(nx-1)*pitch_factor),
                       l/(2*edge_factor+(ny-1)*pitch_factor))
    return dict(inset_m=[lo, hi], min_pitch_m=pitch_factor*d,
                max_diameter_m=max_diameter,
                column_height_below_m=q['height']-q['deck']-q['entablature'],
                entablature_below_m=q['height']-q['deck']-q['column_h'])


def validate_ring(q):
    ranges = limits(q)
    lo, hi = ranges['inset_m']
    i, d = q['inset'], q['diameter']
    if hi < lo - 1e-9:
        raise DesignError('NO_FEASIBLE_COLUMN_SPACING',
                          'No inset fits. Review assumed diameter and documented counts.',
                          field='diameter', actual_m=d, max_m=ranges['max_diameter_m'])
    if i < lo or i > hi+1e-12:
        proposed = min(hi, max(lo, .79*d))
        raise DesignError('COLUMN_EDGE_CLEARANCE' if i < lo else 'COLUMN_PITCH',
                          'Choose an inset inside the interval if it is an assumption. '
                          'If measured, review the other dimensions.',
                          field='inset', actual_m=i, shaft_radius_m=d/2,
                          feasible_m=[lo, hi], suggested_m=proposed,
                          min_pitch_m=ranges['min_pitch_m'])
    if q['roof_z'] >= q['height']:
        raise DesignError('HEIGHT_BUDGET', 'Leave positive height for the roof. '
                          'Review assumed column, deck or entablature height.',
                          field='column_h', actual_m=q['column_h'],
                          exclusive_max_m=ranges['column_height_below_m'],
                          entablature_exclusive_max_m=ranges['entablature_below_m'])


def platform_options(outer, upper, steps=None):
    """Solve equal setbacks on the two axes of a concentric rectangular plinth."""
    if not all(isfinite(x) and x > 0 for x in (*outer, *upper)):
        raise DesignError('BAD_ENVELOPE', 'Use finite positive dimensions in metres.')
    dx, dy = [(a-b)/2 for a, b in zip(outer, upper)]
    if min(dx, dy) < -.001 or abs(dx-dy) > .002:
        raise DesignError('PLATFORM_CONFLICT', 'Offsets do not fit equal steps. Check the '
                          'upper vs outer dimensions or use a different template.',
                          half_differences_m=[dx, dy])
    choices = [steps] if steps is not None else [2, 3, 4, 5]
    return [dict(steps=s, plinth_step=round(max(0., (dx+dy)/2)/(s-1), 9))
            for s in choices if s > 1]
