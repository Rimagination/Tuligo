"""Small runnable contracts. Values here are illustrative, never inferred from a candidate."""
RULES = {
    "size": dict(mesh="Piece", xyz_m=[0.35, None, 0.08]),
    "position": dict(mesh="Piece", anchor="center", xyz_m=[0.0, None, 0.2]),
    "level": dict(mesh="Piece", face="bottom", z_m=0.0),
    "count": dict(pattern="Pin_.*", expected=4),
    "row": dict(ordered=["Pin_a","Pin_b","Pin_c"], pitch_m=0.03),
    "ring": dict(pattern="Pin_.*",center_xy_m=[0,0],radius_m=1.34,expected=12),
    "gap": dict(a="Left", b="Right", axis="x", gap_m=0.01),
    "ray": dict(mesh="Panel", start_m=[0,0,2], end_m=[0,0,-1], expected=False),
    "grid": dict(pattern="Panel|Insert",origin_m=[-.5,-1,0],u_m=[1,0,0],v_m=[0,0,1],
                 depth_m=[0,2,0],cells=[12,10],expected=True,min_fraction=1.0),
    "radial": dict(mesh="Rim", center_m=[0,0,1], radius_m=2, angles_deg=[0,45,90,135,180,225,270,315]),
    "void": dict(at=[0.1,0.4], obstacle="Panel", top_m=0.8, bottom_m=0.1),
    "intersect": dict(a="Plate", b="Bracket", expected=True),
    "ports": dict(a="Outlet", b="Inlet", distance_m=0.0),
    "surface": {"from":"Upstream","to":"Downstream","datum_m":0.0},
    "coplanar": dict(meshes=["Left","Right"], axis="z", side="max"),
    "bevel": dict(mesh="Piece", axes="xz", sides=["min","max"], leg_m=0.003, at=0.5),
    "prism": dict(pairs=[["Surface","Slab"]],flat_verified=True,target_m3=25,tol_m3=0.1),
    "metadata": dict(mesh="Piece",expect={"aec_state":"documented"}),
}
NOTES = {
    "size":"World bounding-box spans. null skips an axis.",
    "position":"World bounds anchor min, center or max. null skips an axis.",
    "level":"World Z coordinate of top or bottom face of bounds.",
    "count":"Full regex match on node names, integer expected.",
    "row":"Increasing, collinear world XY centres at a fixed spacing.",
    "ring":"Full XY ring of matched bounds centres. Check count, radius and equal arc gaps including the seam, all distances in metres.",
    "gap":"Signed min(b) minus max(a) along x, y or z.",
    "ray":"Finite segment vs one mesh. expected=true requires an intersection.",
    "grid":"Cast finite segments from cell centres along depth_m. Full regex on names. Test the mesh union for required surfaces (true) or openings (false). Zero-based [column,row] failures.",
    "radial":"At center_m Z, sample outer radii along XY rays from +X towards +Y in degrees. Repeat at different levels for a profile. Omit designed gaps.",
    "void":"Vertical clear segment. at is [x,y] or a node name. One probe only.",
    "intersect":"Triangle surface contact, including touching. Does not detect containment.",
    "ports":"Distance between two node origins, including empty reference nodes.",
    "surface":"Directed no-rise check on top elevations plus common datum. Use coplanar for equality.",
    "coplanar":"Equal min or max of world bounds along one axis, not full surface flatness.",
    "bevel":"45-degree straight edge relief in an axis-aligned section. axes names the section plane, sides picks the corner, at is a fraction along the remaining axis. Samples three rays. Not a fillet fit.",
    "prism":"Gross volume above preverified level floors with non-overlapping water surfaces.",
    "metadata":"Node extras require aec_id, aec_class, aec_source and aec_state.",
}
FRAME="Metres. World engineering XYZ = glTF (X, -Z, Y). Node names are case sensitive."
def example(kind):
    if kind == "check":
        return {"parameters":{"r":{"value":25,"unit":"mm","source":"drawing 1"}},
                "constraints":[{"id":"width","source":"drawing 1","terms":{"r":2},
                                "min":49.9,"max":50.1,"unit":"mm"}]}
    if kind not in RULES:
        raise ValueError("Choose one of "+", ".join(RULES))
    rule=dict(id="R1",kind=kind,source="drawing 1",**RULES[kind])
    if kind not in ("count","ray","grid","void","intersect","metadata","prism"):
        rule["tol_m"]=0.0001
    return {"metres_per_unit":1,"rules":[rule]}

def describe(kind):
    if not kind:
        return {"frame":FRAME,"kinds":list(RULES),"usage":"tuligo inspect --example size > rules.json"}
    if kind not in RULES:
        raise ValueError("Choose one of "+", ".join(RULES))
    doc=example(kind)
    def field_type(v):
        return {"str":"string","bool":"boolean","int":"integer","float":"number",
                "list":"array","dict":"object"}[type(v).__name__]
    return {"frame":FRAME,"meaning":NOTES[kind],"example":doc,
            "field_types":{k:field_type(v) for k,v in doc["rules"][0].items()}}

