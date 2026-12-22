"""Compile a static architectural scene once. Geometry is read only, in metres, Z up."""
from collections import Counter, defaultdict
from fnmatch import fnmatchcase
import math
from pathlib import Path
import re

import numpy as np

from . import batch
from .engine import camera, delivery
from .engine.glb import read_glb
from .engine.studio import digest


# Match explicit labels only. A node's shape alone is not material evidence.
ROLES = {
    "turf": "grass lawn 草地 草坪 绿地",
    "rc": "concrete reinforced_concrete 混凝土 钢筋混凝土",
    "rc_wet": "concrete_wet wet_concrete 湿混凝土",
    "rc_dark": "concrete_dark dark_concrete 深色混凝土",
    "walk": "paving pavers pavement 铺装 地砖",
    "asphalt": "tarmac 沥青 沥青路面",
    "line": "road_line 道路标线",
    "w_ox": "water_proc process_water 污水",
    "w_blue": "water_clean clean_water water 水 清水",
    "river": "water_eff effluent 河水",
    "brick": "wall_brick brick_wall 砖墙",
    "white": "white_plastic 白塑料",
    "wall": "facade 外墙", "glass": "window_glass 玻璃",
    "roof_metal": "metal_roof 金属屋面", "roof_flat": "flat_roof 平屋面",
    "steel": "galvanized_steel 钢材 镀锌钢", "steel_dark": "dark_steel 深色钢",
    "steel_blue": "blue_steel 蓝色钢",
}
LABELS = {label: role for role, names in ROLES.items() for label in names.split()}
LIGHTS = {"side": ([306., 29.], {}), "day": ([255., 34.], dict(
    fill=.90, direct=8.8, sky=1., haze=.00028, exposure=.86, cloud_cover=.26))}


def _label(name):
    return re.sub(r"[\s-]+", "_", re.sub(r"\.\d{3}$", "", name.strip().casefold()))


def _sport(name):
    return re.search(r"(court|pitch|playground|stadium|sportsfield|tennis|basketball|足球场|球场|运动场|跑道)", name, re.I)


def _lawn(tri, lo, hi):
    """Recognise only rectangles made of two complete triangles sharing a diagonal."""
    if min((hi-lo)[:2]) < 8:
        return False
    top = tri[(np.abs(tri[:, :, 2]-hi[2]) < 1e-5).all(axis=1), :, :2]
    if len(top) != 2:
        return False
    uv = (top-lo[:2])/(hi-lo)[:2]
    if not np.allclose(uv, np.rint(uv), rtol=0, atol=1e-6):
        return False
    a, b = (set(map(tuple, t)) for t in np.rint(uv))
    return len(a) == len(b) == 3 and len(a & b) == 2 and np.all(np.ptp(list(a & b), axis=0) == 1)


def _index(path, style):
    groups, parts, lawn = defaultdict(list), [], set()
    materials, protected = Counter(), set()
    slots = set(style["materials"]) | set(style["pbr"])
    def visit(buf, index, pi, part, matrix, faces, tri):
        doc = buf.doc
        name = doc["nodes"][index].get("name") or f"node_{index}"
        mat = doc["materials"][part["material"]] if "material" in part else {}
        key = mat.get("name") or f"material_{part.get('material', 'null')}"
        materials[key] += 1
        pbr = mat.get("pbrMetallicRoughness", {})
        if (mat.get("alphaMode", "OPAQUE") != "OPAQUE" or "normalTexture" in mat or
                any(k.endswith("Texture") for k in pbr) or "COLOR_0" in part["attributes"]):
            protected.add(key)
        lo, hi = tri.min((0, 1)), tri.max((0, 1))
        idx = len(parts)
        role = LABELS.get(_label(key), _label(key))
        if role == "turf" and not _sport(name) and _lawn(tri, lo, hi):
            lawn.add(idx)
        group = re.split(r"[_./\s-]", name)[0]
        group = re.sub(r"\d+$", "", group) or group
        groups[group].append(idx)
        parts.append((name, key, lo, hi))
    read_glb(path, indexed=True, primitive=visit, retain=False)
    binding = {}
    for key in materials:
        role = LABELS.get(_label(key), _label(key))
        if role in slots and key not in protected and role not in protected:
            binding[key] = role
    bounds = np.array([[lo, hi] for _, _, lo, hi in parts])
    lawn = {i for i in lawn if parts[i][1] in binding}
    return parts, bounds, groups, materials, protected, binding, lawn


def _targets(parts, boxes, groups, focus, details):
    if not 0 <= details <= 8:
        raise ValueError("Use --details 0..8")
    targets = {}
    for expr in focus:
        key, sep, pattern = expr.partition("=")
        delivery.label_name(key)
        if not sep or not pattern or key.casefold() in {"overview", "reverse", *map(str.casefold, targets)}:
            raise ValueError("Use a unique ID=GLOB for each focus")
        ids = [i for i, part in enumerate(parts) if fnmatchcase(part[0].casefold(), pattern.casefold())]
        if not ids:
            raise ValueError("No node matched " + pattern)
        targets[key] = (pattern, ids)
    if focus or not details:
        return targets
    size = np.ptp(boxes.reshape(-1, 3), axis=0)
    span = max(size[:2])
    ranked = []
    for group, ids in groups.items():
        subset = boxes[ids]
        extent = np.ptp(subset.reshape(-1, 3), axis=0)
        width = max(extent[:2])
        # Ignore site-wide base slabs and small repeated hardware.
        if not span*.035 < width < span*.82 or extent[2] < max(.1, size[2]*.025):
            continue
        score = math.log1p(len(ids))*np.cbrt(np.maximum(extent, .1).prod())
        ranked.append((score, group, ids))
    for i, (_, group, ids) in enumerate(sorted(ranked, reverse=True)[:details]):
        targets[f"detail_{i+1}"] = (group, ids)
    return targets


def _aim(boxes, ids, lawn):
    """Use conservative ray/box intersections to rank angles, not to certify visibility."""
    lo, hi = boxes[ids, 0].min(axis=0), boxes[ids, 1].max(axis=0)
    mask = np.ones(len(boxes), dtype=bool)
    mask[ids] = False
    mask[list(lawn)] = False
    others = boxes[mask]
    points = lo + (hi-lo) * np.array([[.5,.5,.65], [.25,.25,.75], [.25,.75,.75],
                                       [.75,.25,.75], [.75,.75,.75]])
    best = None
    for elevation in (25, 42, 58):
        for azimuth in (-42, 44, -136, 140):
            shot = camera.camera((lo, hi), 9/16, azimuth, elevation, 46)
            eye = np.array(shot["eye_m"])
            if eye[2] <= lo[2]:
                continue
            count = 0
            for target in points:
                d = target-eye
                t = (others-eye)/np.where(abs(d) < 1e-10, 1e-10, d)
                start = t.min(axis=1).max(axis=1)
                stop = t.max(axis=1).min(axis=1)
                count += int(((start <= stop) & (stop > 0) & (start < .999)).any())
            if best is None or count < best[0]:
                best = count, shot
            if not count:
                return best
    if best is None:
        raise ValueError("No usable angle for degenerate focus")
    return best


def _landscape(folder, boxes, lawn):
    """Illustrative context. No trees on inferred roof or unclassified open surfaces."""
    lo, hi = boxes[:, 0].min(axis=0), boxes[:, 1].max(axis=0)
    span = max(hi[:2]-lo[:2])
    rng = np.random.default_rng(316)
    trees, shrubs = [], []
    base = max(sorted(lawn), key=lambda i: np.prod((boxes[i, 1]-boxes[i, 0])[:2])) if lawn else None
    z = float(boxes[base, 1, 2] if base is not None else lo[2])
    # Extend terrain outside the site, never across an open basement or tank.
    x0, y0 = lo[:2]
    x1, y1 = hi[:2]
    pad = span*12
    quads = [(x0-pad,y0-pad,x0,y1+pad), (x1,y0-pad,x1+pad,y1+pad),
             (x0,y0-pad,x1,y0), (x0,y1,x1,y1+pad)]
    verts, faces = [], []
    for a,b,c,d in quads:
        i = len(verts)
        verts.extend(((a,b,z-.025), (c,b,z-.025), (c,d,z-.025), (a,d,z-.025)))
        faces.extend(((i,i+1,i+2), (i,i+2,i+3)))
    with (folder/"land.bin").open("xb") as file:
        file.write(np.array(verts,dtype="<f4").tobytes())
        file.write(np.array(faces,dtype="<u4").tobytes())
    def tree(x,y):
        h = float(rng.uniform(4.8,8.3))
        trees.append([round(float(x),3),round(float(y),3),z,int(rng.integers(2)),
                      round(.62*h,2),round(.60*h,2),round(h,2),int(rng.integers(360))])
    # Place the shelter belt well clear of the engineering bounds.
    for axis in (0,1):
        for sign in (-1,1):
            boundary = lo[1-axis] if sign < 0 else hi[1-axis]
            for u in np.arange(lo[axis],hi[axis],max(8.,span/60)):
                v = boundary + sign*rng.uniform(8,19)
                tree(*((u,v) if axis == 0 else (v,u)))
    outside = len(trees)
    if base is not None:
        a,b = boxes[base]
        step = max(10., span/44)
        xy = np.array([(x,y) for x in np.arange(a[0]+5,b[0]-5,step)
                       for y in np.arange(a[1]+5,b[1]-5,step)]).reshape(-1,2)
        xy += rng.uniform(-.8,.8,size=xy.shape)
        # Reject the entire footprint of non-grass primitives, even overhead pipes.
        for i, (low, high) in enumerate(boxes):
            if not len(xy):
                break
            if i in lawn and abs(high[2]-z) < .15:
                continue
            xy = xy[~np.all((xy >= low[:2]-4) & (xy <= high[:2]+4), axis=1)]
        for x,y in xy:
            if rng.random() < .62:
                tree(x,y)
            else:
                shrubs.append([round(float(x),3),round(float(y),3),z,1.35,1.18,1.12])
    mesh = dict(kind="land", file="land.bin", n=len(verts), mat=dict(rgb=[.13,.21,.09], r=1.,m=0.))
    delivery.write(folder/"context.json", dict(meshes=[mesh], trees=trees, shrubs={"0":shrubs}))
    return dict(exterior_trees=outside, lawn_trees=len(trees)-outside, shrubs=len(shrubs),
                rectangular_lawn=base is not None, illustrative_only=True)


def compose(scene, folder, *, focus=None, details=3, landscape=False, light="side", render=None):
    if light not in LIGHTS or render not in (None, "draft", "all"):
        raise ValueError("Unknown lighting or render mode")
    path = Path(scene).resolve(strict=True)
    out = Path(folder).resolve()
    if out.exists():
        raise FileExistsError("Choose a new study folder")
    before = digest(path)
    art = camera.read(Path(__file__).parent/"assets"/"industrial-day.json")
    parts, boxes, groups, materials, protected, binding, lawn = _index(path, art)
    if digest(path) != before:
        raise ValueError("Scene changed while indexing")
    targets = _targets(parts, boxes, groups, focus or [], details)
    site = (boxes[:, 0].min(axis=0), boxes[:, 1].max(axis=0))
    sun, adjustment = LIGHTS[light]
    art.update(adjustment)
    used = set(binding.values())
    art["pbr"] = {k:v for k,v in art["pbr"].items() if k in used}
    # Only override this specific surface. Other primitives on the same node
    # (line markings, equipment) retain their original materials.
    courts = sorted({name for name, key, _, _ in parts if _sport(name) and binding.get(key) == "turf"})
    if courts:
        used.add("court_paint")
        art["surface_overrides"] = {name: {"turf":"court_paint"} for name in courts}
    if landscape:
        used.add("turf")
        used.update(k for k in art["materials"] if k.startswith(("island_tree_", "shrub_", "leaf_")))
    art["materials"] = {k:v for k,v in art["materials"].items() if k in used and k not in protected}
    art["aliases"] = {k:v for k,v in binding.items() if k != v}
    views = {
        "overview": dict(shot=camera.camera(site,9/16,42,36,40), width=2560),
        "reverse": dict(shot=camera.camera(site,9/16,-138,32,40)),
    }
    analysis = {}
    for name, (pattern, ids) in targets.items():
        hits, view = _aim(boxes, ids, lawn)
        views[name] = dict(shot=view)
        analysis[name] = dict(selection=pattern, primitives=len(ids), blocked_rays=hits, rays=5)
    for item in views.values():
        item["shot"].update(azimuth_deg=sun[0], elevation_deg=sun[1])
    plan = dict(scene=str(path), sha256=before, art="art.json", sun=sun, width=1920, spp=128, views=views)
    if landscape and not 15 <= max((site[1]-site[0])[:2]) <= 3000:
        raise ValueError("Automatic landscape requires a site spanning 15..3000 metres")
    out.mkdir(parents=True)
    planting = {}
    if landscape:
        planting = _landscape(out, boxes, lawn)
        plan["context"] = "context.json"
    unknown = sorted(set(materials)-set(binding))
    index = dict(scene_sha256=before, bounds_m=[x.tolist() for x in site], cameras=analysis,
                 groups={k:len(v) for k,v in groups.items()}, materials=materials, mapping=binding,
                 unmatched=unknown, protected=sorted(protected), planting=planting,
                 turf_on_sports_surfaces=courts,
                 scope="Visual proposals only. Confirm material assignments, visibility and ground level.")
    delivery.write(out/"index.json", index)
    delivery.write(out/"art.json", art)
    delivery.write(out/"plan.json", plan)
    warnings = []
    if courts:
        warnings.append("Turf-labelled sports surfaces excluded from planting. Check proposed court finish.")
    if protected:
        warnings.append("Check embedded maps, vertex colours or transparency before rendering.")
    if unknown:
        warnings.append("Some materials have no automatic assignment. See index.json.")
    if any(v["blocked_rays"] for v in analysis.values()):
        warnings.append("Inspect partially obstructed views. See index.json.")
    result = dict(plan=str(out/"plan.json"), report=str(out/"index.json"), scene_sha256=before,
                  views=len(views), view_names=list(views)[:12], pbr_slots=len(art["pbr"]),
                  assigned=len(binding), material_count=len(materials), unmatched=unknown[:6],
                  planting=planting, warnings=warnings, visual_review_required=True,
                  reconstruction_verified=False, delivery_allowed=False, review_required=bool(protected))
    if render and not protected:
        options = {}
        if render == "draft":
            options.update(width=960, spp=16, only=["overview",next(iter(targets),"reverse")])
        result["batch"] = batch.run(out/"plan.json", out/render, **options)
        result["review_required"] = result["batch"]["review_required"]
    return result
