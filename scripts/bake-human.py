"""Build the compact Tuligo adult template from three pinned, CC0 MakeHuman II files.

Pass a folder containing base.obj, default.mhskel and default_weights.mhw.
Only the visible hm08 body group is used. The output stores fitted, clothed
surface regions, a reduced skeleton and the strongest four influences.
"""
import hashlib
import json
import sys
import zlib
from collections import defaultdict
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
SOURCE = "https://github.com/makehumancommunity/makehuman2/tree/4f00e666181d086b9e5717eb222e6388a7631920/data"
FILES = {
    "base.obj": "9e8e529a386823fa0af5aa0cf4f082076f24f0f1a1a904003b2ab2b57b911342",
    "default.mhskel": "3f810b2160ffb3ed7b4f6b3010baedd2153245cbe28d694b4c24a4f98edb2f3c",
    "default_weights.mhw": "bd78ccd60c8a594bcd931444ec441b7c8a40b9d2f9ee4b773b288e52e1e2d6a4",
}


def source(name):
    raw = (Path(sys.argv[1]) / name).read_bytes()
    if hashlib.sha256(raw).hexdigest() != FILES[name]:
        raise ValueError(f"Unexpected {name}. Check the pinned revision at {SOURCE}")
    return raw.decode("utf8")


def basis(x, z):
    z = z / np.linalg.norm(z)
    y = np.cross(z, x)
    y /= np.linalg.norm(y)
    return np.stack([np.cross(y, z), y, z])


def smooth(x):
    t = np.clip(x, 0., 1.)
    return t * t * (3 - 2 * t)


def bake():
    rig = json.loads(source("default.mhskel"))
    weights = json.loads(source("default_weights.mhw"))["weights"]
    group = ""
    points, faces = [], []
    for line in source("base.obj").splitlines():
        if line.startswith("v "):
            points.append(list(map(float, line.split()[1:4])))
        elif line.startswith("g "):
            group = line[2:]
        elif line.startswith("f ") and group == "body":
            faces.append([int(k.split("/")[0]) - 1 for k in line.split()[1:]])
    q = np.array(points)
    quads = np.array(faces)
    assert quads.shape == (13378, 4) and np.max(quads) == 13379
    n = 13380

    def joint(name, tip="head"):
        return q[rig["joints"][rig["bones"][name][tip]]].mean(axis=0)

    # Change the source A-pose to the local +X-facing walk rest pose, in metres.
    # Interpolate from measured shoulder, elbow, wrist, hip and knee landmarks.
    x, y, z = q[:n].T
    torso = np.stack([.097 * (z - .20), .103 * x, 1.008 + .098 * (y - .486)], axis=-1)
    head = np.stack([.104 * (z - .57), .104 * x, 1.78 + .107 * (y - 8.4913)], axis=-1)
    neck = smooth((y - 5.15) / .97)[:, None]
    body = torso * (1 - neck) + head * neck
    reduced = [defaultdict(float) for _ in range(n)]
    landmarks = {}
    for side, sign in (("L", -1), ("R", 1)):
        src = ".R" if sign < 0 else ".L"
        dst = "." + side
        shoulder, elbow, wrist, hip, knee, ankle = [
            joint(k + src) for k in ("upperarm01", "lowerarm01", "wrist",
                                     "upperleg01", "lowerleg01", "foot")]
        palm = joint("finger3-1" + src)
        across = joint("finger2-1" + src) - joint("finger5-1" + src)
        # The open hand has a thumb toward +X. Preserve handedness.
        frame = basis(across, wrist - palm)
        placed = np.array([.024, sign * .251, .908])

        def hand(p):
            return (p - wrist) @ frame.T * .106 + placed

        for digit in range(1, 6):
            for segment in range(1, 4):
                finger = f"finger{digit}-{segment}"
                landmarks[finger + dst] = hand(joint(finger + src)).round(7).tolist()

        def column(a, b, top, bottom, front):
            axis = a - b
            offset = q[:n] - a
            t = offset @ axis / np.dot(axis, axis)
            uv = offset @ basis(front, axis)[:2].T
            return (np.array(top) + t[:, None] * (np.array(top) - bottom)
                    + np.column_stack([uv * .103, np.zeros(n)]))

        arm = column(shoulder, elbow, [-.018, sign * .194, 1.457],
                     [-.043, sign * .237, 1.158], [0., 0., 1.])
        fore = column(elbow, wrist, [-.043, sign * .237, 1.158], placed, across)
        leg = column(hip, knee, [-.011, sign * .09, 1.008],
                     [-.011, sign * .09, .55], [0., 0., 1.])
        shin = column(knee, ankle, [-.011, sign * .09, .55],
                      [-.011, sign * .09, .109], [0., 0., 1.])
        foot = np.stack([.105 * (z - ankle[2]) - .011,
                         .102 * (x - ankle[0]) + sign * .09, .145 * (y + 8.1676)], axis=-1)
        # Use weighted membership around the shoulder and groin to avoid
        # snapping torso vertices to a limb based solely on spatial position.
        arm_mix, leg_mix = np.zeros(n), np.zeros(n)
        for key, pairs in weights.items():
            if not key.endswith(src):
                continue
            if key.startswith(("upperarm", "lowerarm", "wrist", "metacarpal", "finger")):
                mask = arm_mix
            elif key.startswith(("upperleg", "lowerleg", "foot", "toe")):
                mask = leg_mix
            else:
                continue
            for i, v in pairs:
                if i < n:
                    mask[i] += v

        def mix(a, b, amount):
            return a + (b - a) * np.clip(amount[:, None], 0, 1)

        bend = smooth(((q[:n] - elbow) @ (wrist - elbow)) / 3.0 + .5)
        arm = mix(arm, fore, bend)
        arm = mix(arm, hand(q[:n]), smooth(((q[:n] - wrist) @ (wrist - elbow) + 2.8) / 2.3))
        body = mix(body, arm, arm_mix)
        leg = mix(leg, shin, smooth((knee[1] + .7 - y) / 1.4))
        leg = mix(leg, foot, smooth((ankle[1] + .9 - y) / .95))
        body = mix(body, leg, leg_mix)

    # Collapse pairs of twist bones into the current biped, retaining all
    # thirty phalanges. Left/right follow Tuligo's existing walk convention.
    for key, pairs in weights.items():
        suffix = ".L" if key.endswith(".R") else ".R"
        base = key.split(".")[0]
        if base.startswith("finger"):
            bone = base + suffix
        elif base.startswith(("metacarpal", "wrist")):
            bone = "hand" + suffix
        elif base.startswith(("foot", "toe")):
            bone = "foot" + suffix
        elif base.startswith(("lowerleg", "upperleg", "upperarm", "lowerarm")):
            bone = {"lowerleg": "shin", "upperleg": "thigh", "upperarm": "upper_arm",
                    "lowerarm": "forearm"}[base[:-2]] + suffix
        elif base.startswith("neck"):
            bone = "neck"
        elif base in ("spine03", "spine04"):
            bone = "spine"
        elif base in ("root", "pelvis", "spine05"):
            bone = "pelvis"
        elif base.startswith(("spine", "clavicle", "shoulder", "breast")):
            bone = "chest"
        else:
            bone = "head"
        for i, value in pairs:
            if i < n and value > 0:
                reduced[i][bone] += value

    # An opaque training suit smooths the torso and has full-length sleeves.
    trunk = (smooth((y - .2) / 1.8) * smooth((5.5 - y) / 1.6)
             * smooth((1.8 - abs(x)) / .6))
    body[:, 0] += trunk * (np.minimum(body[:, 0], .116) - body[:, 0])
    body[:, 1] *= 1 + .12 * trunk
    # All coordinates for facial details are in the original hm08 frame.
    cx, cy, cz = q[quads].mean(axis=1).T
    fx, fy, fz = body[quads].mean(axis=1).T
    zone = np.where(fz >= .97, "Top", "Tights").astype("<U12")
    zone[(cy > 5.54) & (abs(cx) < .96)] = "Face"
    zone[(cz > 1.32) & ((cx / .301) ** 2 + ((cy - 6.572 + .023 * abs(cx)) / .077) ** 2 < 1)] = "Lips"
    for sign, side in ((-1, "L"), (1, "R")):
        zone[(fz < .925) & (cy > .25) & (cx * sign > 3.68)] = "Hand." + side
        zone[(fz < .138) & (cx * sign > 0)] = "Foot." + side
    # Prevent tiny non-physical skin weights from hybridising face and ankle.
    for i, row in enumerate(reduced):
        if body[i, 2] > 1.555:
            row = {"head": 1.}
        elif body[i, 2] < .135:
            row = {"foot.L" if x[i] < 0 else "foot.R": 1.}
        top = sorted(row.items(), key=lambda e: -e[1])[:4]
        assert top
        reduced[i] = dict(top)
    # Intersect the scalp boundary with triangles. Neighbours must share the
    # inserted edge vertex so hair, ears and forehead meet without cracks.
    hairline = 6.52 + .98 * smooth((z + .35) / .48)
    hairline += .44 * smooth((z - .65) / .76) + .041 * np.sin(9 * x)
    field = y - hairline
    extra = .046 * smooth(field / .25)
    body[:, 1] += .10 * x * extra
    body[:, 0] += .10 * (z - .49) * extra
    coords, triangles, tags, intersections = body.tolist(), [], [], {}
    for (a, b, c, d), tag in zip(quads.tolist(), zone):
        for tri in ([a, b, c], [a, c, d]):
            if tag != "Face" or all(field[i] <= 0 for i in tri):
                triangles.append(tri)
                tags.append(tag)
                continue
            for hair in (False, True):
                polygon = []
                for i, j in zip(tri, tri[1:] + tri[:1]):
                    if (field[i] > 0) == hair:
                        polygon.append(i)
                    if (field[i] > 0) != (field[j] > 0):
                        key = min(i, j), max(i, j)
                        if key not in intersections:
                            t = field[i] / (field[i] - field[j])
                            intersections[key] = len(coords)
                            coords.append((body[i] + t * (body[j] - body[i])).tolist())
                            reduced.append({"head": 1.})
                        polygon.append(intersections[key])
                for j in range(2, len(polygon)):
                    triangles.append([polygon[0], polygon[j - 1], polygon[j]])
                    tags.append("Hair" if hair else "Face")
    payload = dict(points=np.array(coords).round(7).tolist(), faces=triangles, zones=tags,
                   weights=reduced, fingers=landmarks)
    encoded = json.dumps(payload, separators=(",", ":"), sort_keys=True).encode()
    out = ROOT / "src/tuligo/engine/runtime/src/native/geometry/hm08.zlib"
    out.write_bytes(zlib.compress(encoded, 9))


if __name__ == "__main__":
    bake()
