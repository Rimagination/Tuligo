"""Moving air for thin sheets. Distances in metres, times in seconds."""
import numpy as np


def travelling_gusts(grid, seconds, *, seed=0, scale=.5, speed=1.4, modes=18):
    """Sample a frozen, divergence-free eddy field at material points.

    Long modes turn the entire sheet. Short modes arrive at the corners at
    different times. The unit RMS velocity field is additive to the mean wind.
    These are rest-space samples for simulate_sheet, not a fluid solve.
    """
    p = np.asarray(grid, dtype=float)
    t = np.asarray(seconds, dtype=float)
    if (p.ndim != 3 or p.shape[-1] != 3 or min(p.shape[:2]) < 2 or
            t.ndim != 1 or not t.size or not np.isfinite(p).all() or
            not np.isfinite(t).all() or np.any(np.diff(t) <= 0) or
            not np.isfinite([scale, speed]).all() or scale <= 0 or speed <= 0 or
            type(modes) is not int or modes < 1):
        raise ValueError("Invalid grid, time or gust parameters")
    rng = np.random.default_rng(seed)
    out = np.zeros((len(t), *p.shape))
    # Stratify wavelengths to retain a broad gust even with few modes.
    weights = np.geomspace(1., .21, modes)
    for size, w in zip(np.geomspace(4., .24, modes)*scale, weights):
        k, a = rng.normal(size=(2, 3))
        k /= np.linalg.norm(k)
        a -= k * np.dot(a, k)
        a /= np.linalg.norm(a)
        phase = p @ k + speed * rng.uniform(.36, 1.24) * t[:, None, None]
        wave = np.sin((2*np.pi/size)*phase + rng.uniform(0., 2*np.pi))
        out += wave[..., None] * (w*a)
    return out * np.sqrt(2. / np.dot(weights, weights))


def carry_sheet(surface, route, *, fps=24., response=.27, excursion=.32):
    """Move a free simulation with a directed flow, retaining its fast drift.

    A low-pass carrier takes the place of long-term drift. Displacement is
    limited smoothly in 3D and shared by every point. Local acceleration,
    angular motion, lengths and folds are not keyed to the route. The route
    describes the slow trajectory of the air, not per-vertex constraints.
    """
    q = np.asarray(surface, dtype=float)
    path = np.asarray(route, dtype=float)
    if (q.ndim != 4 or q.shape[-1] != 3 or min(q.shape[:3]) < 2 or
            path.shape != (len(q), 3) or not np.isfinite(q).all() or
            not np.isfinite(path).all() or
            not np.isfinite([fps, response, excursion]).all() or
            min(fps, response, excursion) <= 0):
        raise ValueError("Expected finite positions and positive flow parameters")
    centers = q.mean((1, 2))
    radius = min(len(q)-1, int(np.ceil(3 * fps * response)))
    kernel = np.exp(-.5*(np.arange(-radius, radius+1)/(fps * response))**2)
    kernel /= kernel.sum()
    # Odd reflection preserves a constant velocity through either end.
    ext = np.pad(centers, ((radius, radius), (0, 0)), mode='reflect', reflect_type='odd')
    slow = np.stack([np.convolve(col, kernel, mode='valid') for col in ext.T], axis=1)
    drift = centers-slow
    drift /= np.sqrt(1. + (drift*drift).sum(axis=1, keepdims=True)/excursion**2)
    return q + (path + drift - centers)[:, None, None, :]
