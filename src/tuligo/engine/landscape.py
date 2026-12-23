"""Redline extraction and planar landscape layout. Coordinates are source pixels, y down."""
import json
import math
from pathlib import Path
from xml.etree import ElementTree as ET

import cv2
import numpy as np
from PIL import Image, ImageOps
from shapely import LineString, Point, Polygon, affinity, box, get_parts, maximum_inscribed_circle
from shapely import prepare, union_all
from shapely.ops import nearest_points

from ..modeling import curve


def boundary(rgb, crop):
    x, y, w, h = crop
    r, g, b = cv2.split(rgb.astype(np.int16))
    red = ((r > 135) & (r > g + 64) & (r > b + 64)).astype(np.uint8)
    n, regions, stats, _ = cv2.connectedComponentsWithStats(1 - red, connectivity=4)
    candidates = []
    for i in range(1, n):
        u, v, a, d, area = stats[i]
        if u and v and u+a < w and v+d < h and area >= max(100, .002*w*h):
            candidates.append(i)
    if len(candidates) != 1:
        raise ValueError("Expected one closed red boundary. Found %d. Check gaps or specify --crop." % len(candidates))
    mask = (regions == candidates[0]).astype(np.uint8)
    contours, _ = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    ring = max(contours, key=cv2.contourArea).reshape(-1, 2) + [x, y]
    site = Polygon(ring)
    if not site.is_valid or site.area <= 0:
        raise ValueError("Irregular redline interior. Use a cleaner continuous outline.")
    return site, red, mask


def spline(points, closed=False):
    if closed:
        points = [points[-1], *points, *points[:2]]
    p = curve(points, 12)
    if p.shape[1] != 2:
        raise ValueError("Use 2D image coordinates")
    return p[12:-12] if closed else p


def oval(item):
    x, y, a, b, angle = item
    if not (a > 0 and b > 0):
        raise ValueError("Expected positive ellipse radii")
    disk = Point(x, y).buffer(1, quad_segs=40)
    return affinity.rotate(affinity.scale(disk, a, b), angle)


def auto_plan(site, unit):
    """Generate an inner meadow and a secondary walk with branch paths and gate plazas."""
    reach = maximum_inscribed_circle(site, tolerance=.25)
    radius = reach.length
    unit = min(unit, radius / 42)
    inset = min(unit * 45, radius * .40)
    core = max(get_parts(site.buffer(-inset)), key=lambda p: p.area)
    smooth = core.buffer(-.22*inset)
    if not smooth.is_empty:
        core = max(get_parts(smooth), key=lambda p: p.area).buffer(.22*inset)
    loop = core.simplify(.035*inset).exterior
    count = max(12, round(loop.length / (1.45*inset)))
    pts = np.array([loop.interpolate(i/count, normalized=True).coords[0] for i in range(count)])
    angles = np.arange(count) * (math.tau/count)
    # Round sharp turns and vary the edge setback instead of copying the boundary.
    tangent = np.roll(pts, -1, axis=0)-np.roll(pts, 1, axis=0)
    normal = tangent[:, ::-1]*[-1, 1]/np.maximum(np.linalg.norm(tangent, axis=1)[:, None], 1e-6)
    closed = None
    for amplitude in (.36, .12, 0):
        nodes = pts + normal * (inset*amplitude*np.sin(5*angles+.2))[:, None]
        ring = Polygon(spline(nodes.tolist(), True))
        if ring.is_valid and site.covers(ring.buffer(5*unit)):
            closed = nodes.tolist()
            break
    if not closed:
        closed = list(map(list, loop.coords[:-1]))
        ring = Polygon(spline(closed, True))
    if not ring.is_valid or not site.contains(ring):
        raise ValueError("No safe automatic loop. Provide a guided layout.")
    center = site.centroid
    if not ring.contains(center) or center.distance(ring.exterior) < unit*35:
        center = Point(maximum_inscribed_circle(ring, tolerance=.25).coords[0])
    rect = np.asarray(site.minimum_rotated_rectangle.exterior.coords)
    edges = np.diff(rect, axis=0)
    axis = edges[np.argmax(np.linalg.norm(edges, axis=1))]
    axis /= np.linalg.norm(axis)
    side = np.array([-axis[1], axis[0]])
    origin = np.array(center.coords[0])
    main = dict(points=closed, closed=True, width=8*unit)
    paths, plazas, beds, benches = [main], [], [], []
    if center.distance(ring.exterior) > unit*34:
        meadow = []
        for i in range(12):
            a = i*math.tau/12
            ray = 142*math.cos(a)*axis + 89*math.sin(a)*side
            ray *= unit*(1+.075*math.cos(3*a-.28))
            stop = LineString([origin, origin+ray*1.55]).intersection(ring.exterior)
            fraction = 1 if stop.is_empty else min(1, stop.distance(center)*.74/np.linalg.norm(ray))
            meadow.append((origin+ray*fraction).tolist())
        lawn = Polygon(spline(meadow, True))
        if lawn.is_valid and ring.contains(lawn.buffer(10*unit)):
            paths.insert(0,dict(points=meadow, closed=True, width=9.5*unit))
            for i in (1, 5, 8, 10):
                p = Point(meadow[i])
                s = ring.exterior.project(p)
                d = min(ring.exterior.distance(p)*.8, unit*68)
                q = ring.exterior.interpolate((s+d)%ring.length)
                mid = nearest_points(p,ring.exterior)[1]
                bend = .32*np.array(p.coords[0])+.37*np.array(mid.coords[0])+.31*np.array(q.coords[0])
                branch = [meadow[i], bend.tolist(), list(q.coords[0])]
                if site.covers(LineString(spline(branch)).buffer(4*unit)):
                    paths.append(dict(points=branch, width=6.7*unit))
            for i in (2, 7):
                paths.append(dict(kind="deck", points=meadow[i:i+3], width=17*unit))
    for direction in (axis, -axis, -side):
        p = max(closed, key=lambda v: np.dot(v, direction))
        if any(math.dist(p, row[:2]) < 58*unit for row in plazas):
            continue
        q = nearest_points(Point(p+direction*inset*1.7), site.exterior)[1]
        if not site.covers(LineString([p,q])):
            q = nearest_points(Point(p), site.exterior)[1]
        paths.append(dict(points=[p, list(q.coords[0])], width=9*unit))
        theta = math.atan2(direction[1],direction[0])
        across = np.array([-direction[1], direction[0]])
        plazas.append([*p, 20*unit, 27*unit, math.degrees(theta)])
        beds.append([*(p+across*15*unit), 6*unit, 6*unit, 0])
        benches.append([*(p-across*17*unit), math.degrees(theta), 11])
    trees = []
    if paths[0] is not main:
        # Move the accent row far enough inside the promenade to keep trunks off paving.
        inner = lawn.buffer(-18*unit)
        if not inner.is_empty:
            row = max(get_parts(inner), key=lambda p: p.area).exterior
            for t in np.arange(0, row.length, 81*unit):
                p = row.interpolate(t)
                trees.append([*p.coords[0], 13*unit])
    return dict(paths=paths, plazas=plazas, beds=beds, benches=benches, trees=trees)


def layout(site, doc):
    paths, decks = [], []
    for path in doc["paths"]:
        if set(path) - {"points", "closed", "width", "kind"}:
            raise ValueError("Unexpected path field")
        if (path.get("kind", "walk") not in ("walk", "deck")
                or not 0 < path["width"] <= max(doc["crop"][2:])):
            raise ValueError("Use a walk or deck with a positive width")
        pts = spline(path["points"], path.get("closed"))
        strip = LineString(pts).buffer(path["width"]/2)
        (decks if path.get("kind") == "deck" else paths).append(strip)
    if not doc["paths"][0].get("closed"):
        raise ValueError("First path must be a closed lawn loop")
    center = Polygon(spline(doc["paths"][0]["points"], True))
    if not center.is_valid or not site.covers(center):
        raise ValueError("The lawn loop must be simple and inside the redline")
    plazas = union_all([oval(p) for p in doc.get("plazas", [])])
    beds = union_all([oval(p) for p in doc.get("beds", [])]).intersection(site)
    raw_deck = union_all(decks)
    deck = raw_deck.intersection(site).difference(beds)
    fillet = doc["unit"] * 3.2
    raw_walk = union_all([*paths, plazas]).buffer(fillet).buffer(-fillet)
    walk = raw_walk.intersection(site).difference(beds)
    paved = walk.union(deck)
    if paved.geom_type != "Polygon" or paved.is_empty:
        raise ValueError("Paving is disconnected inside the redline. Join paths or remove isolated patches.")
    return dict(lawn=center.difference(paved), walk=walk, deck=deck.difference(walk),
                beds=beds, paved=paved, green=site.difference(paved),
                clipped=raw_walk.union(raw_deck).difference(site))


def plant(site, areas, doc, unit):
    """Fixed accents plus variable radius sampling. Keep the central meadow and paving clear."""
    rng = np.random.default_rng(doc["seed"])
    clear = union_all([areas["lawn"], *[oval(o) for o in doc.get("clearings", [])]])
    field = areas["green"].difference(clear)
    edge = field.boundary
    prepare(field)
    prepare(site)
    trees = []
    grid = {}
    cell = 32 * unit

    def add(x, y, r, fixed=False):
        point = Point(x, y)
        if fixed:
            if not 0 < r <= min(doc["crop"][2:])*.25:
                raise ValueError("Invalid tree radius")
            if not site.contains(point) or areas["paved"].covers(point):
                raise ValueError(f"Tree center on paving or outside site at {x}, {y}")
        elif not field.contains(point):
            return
        gx, gy = math.floor(x/cell), math.floor(y/cell)
        if not fixed:
            for ix in range(gx-1, gx+2):
                for iy in range(gy-1, gy+2):
                    for a, b, size in grid.get((ix, iy), ()):
                        if (x-a)**2 + (y-b)**2 < (.85*(r+size))**2:
                            return
            if edge.distance(point) < r*.61 or site.exterior.distance(point) < r*.72:
                return
        grid.setdefault((gx, gy), []).append((x, y, r))
        trees.append([x, y, r])

    for entry in doc.get("trees", []):
        add(*entry, fixed=True)
    lo, top, hi, bottom = site.bounds
    for i in range(5200):
        r = rng.uniform(11, 18) if i < 2000 else rng.uniform(6, 12)
        add(rng.uniform(lo, hi), rng.uniform(top, bottom), unit * r)
    return trees


def geometry_svg(path, crop, site, areas, trees):
    """Editable, flat vector geometry. Decorative grain and shadows stay in PNGs."""
    root = ET.Element("svg", xmlns="http://www.w3.org/2000/svg", viewBox=" ".join(map(str, crop)))

    def draw(name, geom, color, **attrs):
        rings = []
        for p in get_parts(geom):
            if p.geom_type == "Polygon":
                for ring in [p.exterior, *p.interiors]:
                    rings.append("M"+" ".join(f"{x:.4f},{y:.4f}" for x, y in ring.coords)+"Z")
        if rings:
            ET.SubElement(root, "path", {"id": name, "d": " ".join(rings), "fill": color,
                                          "fill-rule": "evenodd", **attrs})

    draw("site", site, "#a5b164")
    for layer, color in [("lawn", "#dfe48b"), ("deck", "#dac4a2"), ("walk", "#f2eee3"), ("beds", "#849447")]:
        draw(layer, areas[layer], color)
    clip = ET.SubElement(root, "clipPath", id="clip")
    ET.SubElement(clip, "use", href="#site")
    group = ET.SubElement(root, "g", {"id": "trees", "clip-path": "url(#clip)", "fill": "#6e853e"})
    for x, y, r in trees:
        ET.SubElement(group, "circle", cx=str(x), cy=str(y), r=str(r))
    draw("redline", site, "none", stroke="#ba3424", **{"stroke-width": "1"})
    ET.ElementTree(root).write(path, encoding="utf-8", xml_declaration=True)


def circulation(areas, doc):
    """Test named points against the same eroded paving component, excluding seat footprints."""
    points = doc.get("checkpoints", {})
    if not points:
        return None
    width = doc.get("clear_width_px", 0)
    if not math.isfinite(width) or width < 0:
        raise ValueError("Expected nonnegative clear_width_px")
    obstacles = []
    for x,y,angle,length in doc.get("benches", []):
        a, b = length*doc["unit"]/2, 1.3*doc["unit"]
        seat = affinity.rotate(box(x-a,y-b,x+a,y+b),angle)
        if not areas["paved"].covers(seat):
            raise ValueError(f"Bench extends beyond paving at {x}, {y}")
        obstacles.append(seat)
    usable = areas["paved"].difference(union_all(obstacles)).buffer(-width/2)
    if not any(all(part.covers(Point(p)) for p in points.values()) for part in get_parts(usable)):
        raise ValueError("Checkpoints do not share a clear route. Check widths, seats and entrances.")
    return dict(points=list(points), clear_width_px=width, connected=True, benches_checked=len(obstacles),
                scope="2D paving less bench footprints, disk clearance at checkpoints and between them")


def run(image, folder, *, plan=None, crop=None, seed=None, width=1792, height=1200, font=None,
        concept_scale=None):
    from .plan_render import render

    out = Path(folder)
    if out.exists():
        raise FileExistsError("Choose a new landscape output directory")
    if not (256 <= width <= 4096 and 256 <= height <= 4096 and width*height <= 9_000_000):
        raise ValueError("Use 256..4096 per side, up to 9 MP")
    doc = json.loads(Path(plan).read_text("utf-8-sig")) if plan else {}
    allowed = {"crop", "seed", "paths", "plazas", "beds", "trees", "clearings", "benches",
               "labels", "context", "unit", "source", "mode", "concept_scale", "checkpoints",
               "clear_width_px", "water_views", "bank_shrubs", "visitors"}
    if set(doc) - allowed:
        raise ValueError("Unknown landscape keys: " + str(sorted(set(doc) - allowed)))
    with Image.open(image) as file:
        source = ImageOps.exif_transpose(file)
        crop = crop or doc.get("crop") or [0, 0, *source.size]
        x, y, w, h = crop
        if (not all(type(i) is int for i in crop) or min(x,y) < 0 or min(w,h) < 32
                or x+w > source.width or y+h > source.height or w*h > 24_000_000):
            raise ValueError("Invalid crop or more than 24 MP input")
        rgb = np.asarray(source.crop((x, y, x+w, y+h)).convert("RGB"))
    site, red, mask = boundary(rgb, crop)
    unit = doc.get("unit", math.sqrt(site.area/140000))
    if not .01 <= unit <= min(w,h)/32:
        raise ValueError("Invalid drawing unit")
    if seed is None:
        seed = doc.get("seed", 42)
    if type(seed) is not int or seed < 0:
        raise ValueError("Use a nonnegative integer seed")
    if "paths" not in doc:
        doc.update(auto_plan(site, unit))
        mode = "automatic"
    else:
        mode = "guided"
    doc.update(crop=crop, seed=seed, unit=unit, mode=mode)
    if not doc["paths"]:
        raise ValueError("Provide a closed lawn path")
    if concept_scale is None:
        concept_scale = doc.get("concept_scale")
    if concept_scale is not None:
        if not math.isfinite(concept_scale) or concept_scale <= 0:
            raise ValueError("Use a finite positive --concept-scale in metres per source pixel")
        doc["concept_scale"] = concept_scale
    areas = layout(site, doc)
    routes = circulation(areas, doc)
    trees = plant(site, areas, doc, unit)
    clean, annotated = render(rgb, red, mask, site, areas, trees, doc, width, height, font)
    result = dict(mode=mode, folder=str(out.resolve()), size=[width, height], crop=crop,
                  image=str(Path(image).resolve()), seed=doc["seed"], trees=len(trees),
                  boundary_pixels=int(mask.sum()), polygon_area_px2=round(site.area, 2),
                  paved_area_px2=round(areas["paved"].area, 2),
                  lawn_area_px2=round(areas["lawn"].area, 2),
                  clipped_paving_px2=round(areas["clipped"].area, 2),
                  outside_paving_px2=round(areas["paved"].difference(site).area, 6),
                  connected_paving=areas["paved"].geom_type == "Polygon",
                  coordinates="source pixels, not surveyed", outputs=["plan.png", "clean.png", "layout.svg", "plan.json"])
    if routes:
        result["circulation"] = routes
    if doc.get("water_views") and concept_scale is None:
        result["water_views"] = "not evaluated without --concept-scale"
    out.mkdir(parents=True, exist_ok=False)
    if concept_scale is not None:
        from .park_model import build
        result["model"] = build(out/"study.glb", site, areas, trees, doc)
        result["outputs"].append("study.glb")
    clean.save(out/"clean.png")
    annotated.save(out/"plan.png")
    geometry_svg(out/"layout.svg", crop, site, areas, trees)
    for name, content in (("plan", doc), ("report", result)):
        (out/(name+".json")).write_text(json.dumps(content, ensure_ascii=False, indent=2,
                                                    allow_nan=False)+"\n", encoding="utf8")
    return result
