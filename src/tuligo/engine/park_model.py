"""Concept-scale solids from the same clipped landscape surfaces used in the drawing."""
import math

import numpy as np
from shapely import (LineString, Point, Polygon, box, constrained_delaunay_triangles, get_parts,
                     orient_polygons, set_precision, union_all)

from ..modeling import _scene
from . import arch_mesh as mesh
from .glb import read_glb, hit
from .landscape import spline
from .park_trees import leaf_materials, shrub, tree
from .park_visitors import visitors


COLORS = {
    "Walk": [.81,.74,.60], "Deck": [.55,.29,.115], "Lawn": [.46,.61,.16],
    "Grove": [.23,.38,.09], "Planting": [.12,.27,.065], "Water": [.11,.39,.49],
    "Road": [.39,.405,.408], "Context": [.70,.69,.615], "Building": [.88,.86,.79],
    "Trunk": [.17,.085,.038], "Seat": [.47,.205,.06], "Leg": [.115,.13,.122],
}


def solid(name, material, geom, z0, z1, xy, description):
    """Extrude each component, retaining holes and disjoint islands."""
    polys = [p for p in get_parts(set_precision(geom, .001)) if p.geom_type == "Polygon" and p.area > 0]
    if not polys:
        return
    mesh.local()
    mesh.group(name, material, description)
    for part in polys:
        # Reflect source Y before orienting the boundary in the Z-up world.
        shape = orient_polygons(Polygon(xy(part.exterior.coords), [xy(r.coords) for r in part.interiors]))
        triangles = orient_polygons(constrained_delaunay_triangles(shape))
        cap = np.array([list(t.exterior.coords)[:3] for t in triangles.geoms])
        vertices = np.pad(cap, ((0,0),(0,0),(0,1)))
        vertices[:,:,2] = z1
        mesh.add(material, vertices)
        vertices[:,:,2] = z0
        mesh.add(material, vertices[:,::-1])
        for ring in [shape.exterior,*shape.interiors]:
            wall = np.zeros((2,len(ring.coords),3))
            wall[:,:,:2] = ring.coords
            wall[0,:,2], wall[1,:,2] = z0,z1
            mesh.strip(material,wall)


def context_solids(doc, site, xy, description):
    x,y,w,h = doc["crop"]
    surroundings = box(x,y,x+w,y+h).difference(site)
    ctx = doc.get("context",{})
    river = Polygon(ctx.get("water",[])).intersection(surroundings)
    roads = union_all([LineString(spline(road["points"])).buffer(road["width"]*.5)
                       for road in ctx.get("roads",[])]).intersection(surroundings).difference(river)
    bank = surroundings.difference(river.union(roads))
    solid("Existing_land","Context",bank,-1,0,xy,description)
    solid("Existing_water","Water",river,-1,-.33,xy,description)
    solid("Existing_roads","Road",roads,-1,0,xy,description)
    for i, points in enumerate(ctx.get("roofs",[])):
        solid(f"Context_block_{i:02d}","Building",Polygon(points).intersection(bank),0,3.6,xy,description)
    return bank.difference(union_all([Polygon(p) for p in ctx.get("roofs",[])]))


def river_planting(doc, bank, xy, description):
    """Plant on the land side of the original shoreline, never across crop edges."""
    scale = doc["concept_scale"]
    water = orient_polygons(Polygon(doc["context"]["water"]))
    if water.is_empty or not water.is_valid:
        raise ValueError("Bank planting requires a simple water polygon")
    # Reserve openings along the requested bench sight lines.
    views = [LineString([doc["benches"][i][:2], (x,y)]) for i,x,y in doc.get("water_views",[])]
    field = bank.buffer(-.32/scale).difference(union_all(views).buffer(1.5/scale))
    x,y,w,h = doc["crop"]
    frame = box(x,y,x+w,y+h)
    shore = water.exterior.intersection(frame)
    field = field.intersection(frame.buffer(-1.85/scale))
    if shore.length*scale > 10000:
        raise ValueError("Check the concept scale for this shoreline")
    rng = np.random.default_rng([doc["seed"], 81])
    palette = [(98,136,90),(145,163,79),(125,153,89),(173,182,99),(97,128,68)]
    for i, color in enumerate(palette):
        for j, factor in enumerate((.76,1.08,1.46)):
            mesh.paint(f"Foliage_bank_{i}_{j}",((np.array(color)/255)**2.2*factor).tolist(),.95)
    n = 0
    for line in get_parts(shore):
        t = 0.
        while t < line.length:
            # The CCW exterior has water on its left in source coordinates.
            p = np.array(line.interpolate(t).coords[0])
            step = rng.uniform(1.09,1.60)/scale
            t += step
            dx,dy = np.array(line.interpolate(t).coords[0])-p
            length = math.hypot(dx,dy)
            if length < step*.5:
                continue
            normal = np.array([dy,-dx])/(length*scale)
            drift = math.sin(t*scale*.41)+.55*math.sin(t*scale*.91)
            if drift < -1.31:
                continue
            for row in range(2 if drift > -.31 else 1):
                pos = p + (rng.uniform(.46,.93)+row*1.32)*normal + row*.47*np.array([dx,dy])
                if not field.contains(Point(pos)):
                    continue
                r = rng.uniform(.88,1.23)
                height = rng.uniform(.57,1.02) + row*.14
                tone = int((t*scale//7 + rng.integers(0,3)) % len(palette))
                shrub(n,xy(pos),r,height,tone,rng,description)
                n += 1
    return n


def check_projection(path, layers, trees, xy, doc):
    """Read back actual GLB positions. Compare horizontal top areas and trunk centres."""
    nodes,_ = read_glb(path)
    scale = doc["concept_scale"]
    errors = {}
    for name, geom in layers.items():
        measured = 0.
        if name in nodes:
            tri = nodes[name][0]
            a,b,c = tri.transpose(1,0,2)
            projected = np.cross(b-a,c-a)[:,2] / 2
            measured = float(projected[projected>0].sum())
        expected = geom.area*scale**2
        if not math.isclose(measured, expected, rel_tol=.0001, abs_tol=.02):
            raise ValueError(f"Projected GLB area mismatch in {name}: {measured} / {expected}")
        errors[name] = round(measured-expected,6)
    tree_error = 0.
    for i,(x,y,r) in enumerate(trees):
        vertices = nodes[f"Tree_{i:03d}"][0].reshape(-1,3)
        foot = vertices[vertices[:,2]==0,:2]
        actual = (foot.max(axis=0)+foot.min(axis=0))/2
        tree_error = max(tree_error, float(np.linalg.norm(actual-xy([x,y]))))
    if tree_error > .001:
        raise ValueError("GLB tree positions diverge from the plan")
    views = []
    bounds = {name:(tri.min(axis=(0,1)),tri.max(axis=(0,1))) for name,(tri,_) in nodes.items()}
    for bench, x, y in doc.get("water_views", []):
        eye = [*xy(doc["benches"][bench][:2]), 1.15]
        # Continue 1 mm below the nominal surface to include a hit at the endpoint.
        target = [*xy([x,y]), -.331]
        low,high = np.minimum(eye,target), np.maximum(eye,target)
        first = min(((distance, name) for name,(tri,_) in nodes.items()
                     if (bounds[name][0] <= high).all() and (bounds[name][1] >= low).all()
                     if (distance := hit(tri,eye,target)[1]) is not None), default=(None,None))
        views.append(dict(bench=bench, eye_z_m=eye[2], target_px=[x,y], first_hit=first[1],
                          distance_m=first[0], sees_water=first[1]=="Existing_water"))
    return dict(area_difference_m2=errors, trunks_checked=len(trees),
                max_trunk_error_m=tree_error, water_views=views)


def build(path, site, areas, trees, doc):
    scale = doc["concept_scale"]
    for bench, _, _ in doc.get("water_views", []):
        if type(bench) is not int or not 0 <= bench < len(doc.get("benches", [])):
            raise ValueError("Water view must identify a bench by zero-based index")
    planting = doc.get("bank_shrubs",False)
    if type(planting) is not bool or (planting and not doc.get("context",{}).get("water")):
        raise ValueError("Use bank_shrubs=true with a context water polygon")
    origin = np.array(site.centroid.coords[0])

    def xy(points):
        return (np.asarray(points)-origin)*[scale,-scale]

    description = f"Concept only, assumed {scale:g} m/image pixel. No surveyed dimensions or heights."
    rng = np.random.default_rng(doc["seed"])
    layers = dict(Walk=areas["walk"], Deck=areas["deck"], Lawn=areas["lawn"].difference(areas["beds"]),
                  Planting=areas["beds"], Grove=areas["green"].difference(areas["lawn"].union(areas["beds"])))
    with _scene():
        for material,color in COLORS.items():
            mesh.paint(material, color, .8)
        leaf_materials()
        if doc.get("context"):
            bank = context_solids(doc, site, xy, description)
        for name,geom in layers.items():
            solid(name,name,geom,-1,0,xy,description)
        for i,(x,y,r) in enumerate(trees):
            tree(i,xy([x,y]),r*scale,rng,description)
        for i,(x,y,angle,length) in enumerate(doc.get("benches",[])):
            mesh.local(-math.radians(angle),*xy([x,y]),0)
            mesh.group(f"Bench_{i:03d}","Bench",description)
            span = length*doc["unit"]*scale
            depth = 2.6*doc["unit"]*scale
            for j in range(4):
                mesh.box("Seat",0,(j-1.5)*depth/4,.416,span,depth*.22,.068)
            for j in (-1,1):
                mesh.box("Leg",j*span*.36,0,.191,span*.057,depth*.85,.382)
        shrubs = river_planting(doc,bank,xy,description) if planting else 0
        poses = visitors(doc, areas, trees, xy, description)
        compact = {name for name in mesh.parts if name.startswith(("Tree_","Shrub_","Visitor_"))}
        stats = mesh.export(path,compact=compact)
    return dict(file=path.name, scale_assumed_m_per_px=scale, surveyed=False, origin_px=origin.tolist(),
                shrubs=shrubs, visitors=sum(poses.values()), poses=poses,
                trees=len(trees), benches=len(doc.get("benches",[])), **stats,
                readback=check_projection(path,layers,trees,xy,doc))
