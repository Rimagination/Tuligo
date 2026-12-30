"""Walking contacts and leg IK. Right-handed metres, walking along +X."""
from dataclasses import dataclass
from math import sin, cos, pi, radians
import numpy as np


@dataclass
class Leg:
    foot: np.ndarray
    pitch: float
    yaw: float
    ankle: np.ndarray
    knee: np.ndarray
    hip: np.ndarray
    phase: float
    planted: bool


def knee_position(ankle, hip, shin=.441, thigh=.458, pole=(1., 0., 0.)):
    """Intersection of two spheres on the forward side of the leg."""
    axis = np.asarray(hip, dtype=float)-ankle
    length = np.linalg.norm(axis)
    if not (abs(shin-thigh) < length <= shin+thigh):
        raise ValueError("Leg cannot reach the foot target")
    axis /= length
    fwd = pole-np.dot(pole, axis)*axis
    norm = np.linalg.norm(fwd)
    if norm < 1e-8:
        raise ValueError("Knee pole parallel to leg")
    a = (length*length + shin*shin - thigh*thigh)/(2*length)
    return ankle + axis*a + fwd*(np.sqrt(max(0., shin*shin-a*a))/norm)


def _ease(t):
    t = min(max(t, 0.), 1.)
    return t*t*(3-2*t)


def walking_pose(t, strikes, *, width=.18, shin=.441, thigh=.458, heel=-.082,
                 toe=.213, ankle_height=.109, stance=.603, sole_profile=None,
                 weight_transfer=False):
    """Alternate L/R heel-strikes given as (time, shoe origin X).

    First event is left. Supply a preceding and a following pair outside the
    shot. Stance and swing share a continuous toe pivot. Pitch and yaw are in
    degrees, for Waterframe node edits. Lengths assume adult scale by default.
    With weight_transfer, the pelvis sinks during load acceptance, rises at
    single support and rolls towards the unloaded leg. The swing foot clears
    the ground early, then lowers independently of the forward reach.
    """
    events = np.asarray(strikes, dtype=float)
    if (events.ndim != 2 or events.shape[1]!=2 or len(events)<4 or
            not np.isfinite(events).all() or np.any(np.diff(events,axis=0)<=0)
            or not events[1,0] <= t < events[-2,0] or not .52 < stance < .7):
        raise ValueError("Expected ordered walking contacts bracketing the shot")
    i = np.searchsorted(events[:,0], t, side='right')-1
    start, x = events[i]
    stop, next_x = events[i+1]
    alpha = (t-start)/(stop-start)
    side = 1 if i%2 else -1
    # Interpolate the *two* touchdown offsets so varying stride lengths do
    # not introduce a positional discontinuity when support changes feet.
    front = (1-alpha)*(next_x-x)+alpha*(events[i+2,1]-next_x)
    pelvis = np.array([x+(next_x-x)*alpha-.44*front-.008*sin(2*pi*alpha),
                       width*.5+side*.023*sin(pi*alpha),
                       ankle_height+shin+thigh-.043+.017*sin(pi*alpha)**2
                       +.013*max(0., cos(2*pi*alpha))**4])
    if weight_transfer:
        # Preserve velocity at a heel strike even with unequal step lengths.
        times, marks = events.T
        centers = marks - .445 * np.diff(marks, append=marks[-1])
        def slope(k):
            return (centers[k+1]-centers[k-1]) / (times[k+1]-times[k-1])
        travel = (centers[i] + (centers[i+1]-centers[i])*_ease(alpha)
                  + (stop-start)*alpha*(1-alpha)*
                  ((1-alpha)*slope(i)-alpha*slope(i+1)))
        load = sin(pi*(alpha-.085))
        pelvis = np.array([travel+.0055*sin(2*pi*alpha),
                           width*.5 + side*.033*sin(pi*(alpha+.043)),
                           ankle_height+shin+thigh-.048+.037*load**2])
    legs = {}
    for j in [i-1, i]:
        s = 1 if j%2 else -1
        a, x0 = events[j]
        b, x1 = events[j+2]
        p = (t-a)/(b-a)
        u = max(0., (p-stance)/(1.-stance))
        # Heel rocker, stationary sole, push through toe, recovery and heel strike.
        if p <= stance:
            pitch = -14*(1.-_ease(p/.094))+34*_ease((p-.39)/(stance-.39))
        else:
            pitch = 34+7*_ease(u/.138)-41*_ease((u-.138)/.435)-14*_ease((u-.573)/.38)
        reach = _ease(u)
        lift = .036*sin(pi*u)**2
        if weight_transfer:
            if p <= stance:
                pitch = -11*(1-_ease(p/.102))+36*_ease((p-.415)/(stance-.415))
            else:
                pitch = (36+9*_ease(u/.145)-45*_ease((u-.145)/.465)
                         -11*_ease((u-.61)/.31))
                # Advance the heel under the knee before extending the shin.
                reach -= .64*u**2*(1-u)**2
                lift = (.023 + .012*cos(pi*u))*sin(pi*u)**2
        roll = radians(pitch)
        pivot = heel if pitch < 0 else toe
        yaw = s*(4.4+1.9*sin(pi*u)**2)
        shift = pivot*(1-cos(roll))
        support = pivot*sin(roll)
        if sole_profile is not None:
            profile = np.asarray(sole_profile, dtype=float)
            support = np.max(profile[:, 0]*sin(roll)-profile[:, 1]*cos(roll))
        origin = np.array([x0+(x1-x0)*reach+shift*cos(radians(yaw)),
                           width*(s+1)*.5+s*.019*sin(pi*u)**2+shift*sin(radians(yaw)),
                           support+lift])
        ox = -.007*cos(roll)+ankle_height*sin(roll)
        ankle = origin+np.array([ox*cos(radians(yaw)), ox*sin(radians(yaw)),
                                 .007*sin(roll)+ankle_height*cos(roll)])
        hip = pelvis+[.038*cos(pi*p*2), s*.087, -.006*cos(2*pi*p)]
        if weight_transfer:
            hip = pelvis+[.016*cos(2*pi*(p+.038)), s*.084, .0048*sin(2*pi*(p-.04))]
            # Lower the body as a unit when a long stride would lock either knee.
            radius = shin+thigh-.0018
            dz = np.sqrt(max(0., radius**2-np.sum((hip[:2]-ankle[:2])**2)))
            drop = max(0., hip[2]-ankle[2]-dz)
            if drop:
                hip[2] -= drop
                pelvis[2] -= drop
                for other in legs.values():
                    other.hip[2] -= drop
                    other.knee = knee_position(other.ankle, other.hip, shin, thigh, (1.,-s*.086,0.))
        knee = knee_position(ankle,hip,shin,thigh,(1.,s*.086,0.))
        legs['L' if s==-1 else 'R'] = Leg(origin, pitch, yaw, ankle, knee, hip, p, p<=stance)
    return pelvis, legs
