"""Bounce light for a projected rectangular mesh, before shutter integration."""
import cv2 as cv
import numpy as np


def _fade(a, b, x):
    u = np.clip((x - a) / (b - a), 0., 1.)
    return u * u * (3. - 2. * u)


def surface_fill(image, xy, incident, strength=1., tint=(.85, 1.13, 1.46)):
    """Lift shadow detail within a deformed surface. Inputs use BGR8 and pixel coordinates.

    Pass an (H,W,2) grid and one incidence factor per cell. Use the returned
    frame for shutter sampling so motion affects paper and bounce identically.
    """
    if strength <= 0 or not np.isfinite(xy).all():
        return image
    x, y = np.maximum(np.floor(xy.min((0, 1))).astype(int) - 6, 0)
    r, b = np.minimum(np.ceil(xy.max((0, 1))).astype(int) + 6, image.shape[1::-1])
    if x >= r or y >= b:
        return image
    mask = np.zeros((b-y, r-x), np.uint8)
    light = np.zeros_like(mask)
    v = np.rint((xy - [x, y])*16.).astype(np.int32)
    cells = np.stack([v[:-1, :-1], v[:-1, 1:], v[1:, 1:], v[1:, :-1]], 2)
    for c, power in zip(cells.reshape(-1, 4, 2), incident.ravel(), strict=True):
        cv.fillConvexPoly(mask, c, 255, shift=4)
        cv.fillConvexPoly(light, c, int(255*power), shift=4)
    # Protect the antialiased edge and compensate for the subpixel undulation
    # between mesh samples. Feather only toward the interior.
    dist = cv.distanceTransform(mask, cv.DIST_L2, 5)
    weight = _fade(1.35, 4.35, dist)
    patch = image[y:b, x:r]
    lum = cv.cvtColor(patch, cv.COLOR_BGR2GRAY).astype('f')
    span = max(15, round(min(mask.shape)*.14))
    box = lambda z: cv.boxFilter(z, -1, (span, span))
    mean = box(weight * lum) / np.maximum(.015, box(weight))
    # Bound bright strokes and any high-luminance background pixels near a fold.
    bounce = .65*lum*_fade(5, 35, mean)*_fade(153, 35, mean)*_fade(219, 118, lum)
    diffuse = cv.GaussianBlur(light, (0, 0), 2.6).astype('f')/255.
    bounce += diffuse*(1.8 + .11*lum)*_fade(193, 109, lum)*_fade(3, 28, lum)
    lift = np.minimum(bounce, .83*mean) * weight * float(strength)
    result = image.copy()
    rgb = patch + lift[:, :, None]*np.array(tint, dtype='f')
    result[y:b, x:r] = np.clip(np.rint(rgb), 0, 255)
    return result
