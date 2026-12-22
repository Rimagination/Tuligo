"""Optional checks for static GLB deliveries. Keep format, geometry and application rules separate."""
import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess

import numpy as np
from .diagnostics import limit_size
from .glb import read_glb


def fingerprint(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def standard(scene):
    node = shutil.which("node")
    if not node:
        return {"status":"unavailable","reason":"Node.js not found. Khronos validation did not run."}
    proc = subprocess.run([node, str(Path(__file__).with_name("validator")/"run.cjs"), str(scene)],
                          capture_output=True, timeout=90)
    if proc.returncode:
        return {"status":"unavailable","reason":proc.stderr.decode("utf8","replace")[:240]}
    doc = json.loads(proc.stdout)
    issues = doc["issues"]
    return dict(status="fail" if issues["numErrors"] else "pass", version=doc["validatorVersion"],
                errors=issues["numErrors"], warnings=issues["numWarnings"], truncated=issues["truncated"],
                messages=issues["messages"])


def orientation(tri):
    """By connected shell, using exact seam welding. Open sheets have no defined signed volume."""
    vertices, inv = np.unique(tri.reshape(-1,3),axis=0,return_inverse=True)
    faces = inv.reshape(-1,3)
    edges = faces[:,[0,1,1,2,2,0]].reshape(-1,2)
    n = len(vertices)
    # Parallel disjoint sets, decreasing root indices ensure termination.
    root = np.arange(n)
    while True:
        a,b = root[edges].T
        if np.array_equal(a,b):
            break
        np.minimum.at(root,np.maximum(a,b),np.minimum(a,b))
        while not np.array_equal(root,root[root]):
            root = root[root]
    u,v = edges.T
    key = np.minimum(u,v)*n+np.maximum(u,v)
    unique, labels, counts = np.unique(key,return_inverse=True,return_counts=True)
    balance = np.bincount(labels.ravel(),weights=np.sign(u-v))
    opened = set(root[unique[counts!=2]//n])
    inconsistent = set(root[unique[(counts==2)&(balance!=0)]//n])
    group = root[faces[:,0]]
    a,b,c = tri.transpose(1,0,2)-vertices[group]
    signed = np.einsum('ij,ij->i',a,np.cross(b,c))
    volume = np.bincount(group,weights=signed)
    closed = set(np.unique(group))-opened-inconsistent
    return dict(closed=len(closed), open_or_nonmanifold=len(opened),
                inconsistent=len(inconsistent), inward=sum(int(volume[i]<0) for i in closed))


def check_geometry(path, ground, tolerance):
    problems=[]
    stats=dict(primitives=0,triangles=0,closed=0,inward=0,open_or_nonmanifold=0,inconsistent=0)
    low = np.full(3,np.inf)
    high = -low
    def visit(buf,i,pi,part,matrix,faces,tri):
        node = buf.doc["nodes"][i]
        def add(code,level="error",**fields):
            problems.append(dict(code=code,severity=level,node=node.get("name",f"node_{i}"),
                                 node_index=i,primitive=pi,**fields))
        stats["primitives"]+=1
        stats["triangles"]+=len(tri)
        low[:] = np.minimum(low,tri.min((0,1)))
        high[:] = np.maximum(high,tri.max((0,1)))
        attrs = part["attributes"]
        count = buf.doc["accessors"][attrs["POSITION"]]["count"]
        for key,index in attrs.items():
            actual=buf.doc["accessors"][index]["count"]
            if actual!=count:
                add("ATTRIBUTE_COUNT",attribute=key,vertices=count,values=actual)
        # Mirrored instances reverse their effective front faces in glTF.
        if np.linalg.det(matrix[:3,:3])<0:
            tri=tri[:,[0,2,1]]
        a,b,c=tri.transpose(1,0,2)
        bad=np.count_nonzero(np.linalg.norm(np.cross(b-a,c-a),axis=1)==0)
        if bad:
            add("DEGENERATE",count=int(bad))
        shell=orientation(tri)
        for key,n in shell.items():
            stats[key]+=n
        if shell["inconsistent"]:
            add("MIXED_WINDING","review",components=shell["inconsistent"])
        if shell["inward"]:
            mat=buf.doc["materials"][part["material"]] if "material" in part else {}
            add("INWARD_SHELL","review",components=shell["inward"],double_sided=mat.get("doubleSided",False),
                hint="Check face winding and normals. Enclosed cavities can be intentional.")
    read_glb(path,indexed=True,primitive=visit,retain=False)
    if ground is not None and abs(low[2]-ground)>tolerance:
        problems.append(dict(code="GROUND",severity="error",actual_m=float(low[2]),expected_m=ground,
                             offset_m=float(low[2]-ground),tol_m=tolerance))
    stats.update(min_xyz_m=low.tolist(),max_xyz_m=high.tolist(),size_xyz_m=(high-low).tolist(),
                 frame="engineering X,Y,Z = glTF X,-Z,Y")
    state = "fail" if any(p["severity"]=="error" for p in problems) else "review" if problems else "pass"
    return dict(status=state,stats=stats,issues=problems)


def check_image(image):
    from PIL import Image
    with Image.open(image) as im:
        im.load()
        grey=im.convert("L")
        lo,hi=grey.getextrema()
        return dict(status="review" if lo==hi else "pass",width=im.width,height=im.height,
                    luminance_range=[lo,hi],sha256=fingerprint(image))


def validate(scene, *, ground=None, tolerance=1e-5, image=None, report=None, limit=4):
    limit_size(limit)
    if (ground is not None and not math.isfinite(ground)) or not math.isfinite(tolerance) or tolerance<0:
        raise ValueError("Supply a finite ground level and nonnegative tolerance in metres")
    path=Path(scene).resolve(strict=True)
    digest=fingerprint(path)
    fmt=standard(path)
    try:
        mesh=check_geometry(path,ground,tolerance)
    except (ValueError,KeyError,TypeError,IndexError,OverflowError,RecursionError,struct.error) as exc:
        mesh=dict(status="unmeasured",issues=[dict(code="STATIC_READER",severity="review",detail=str(exc))])
    proof=check_image(Path(image)) if image else {"status":"not_requested"}
    if digest!=fingerprint(path):
        raise RuntimeError("Model changed during validation")
    untested=["design dimensions unless separately declared","appearance and image-to-model correspondence"]
    if ground is None:untested.append("ground datum")
    if mesh.get('stats',{}).get('open_or_nonmanifold'):
        untested.append("inside/outside of open, split or nonmanifold primitives")
    passed=fmt["status"]==mesh["status"]=="pass" and proof["status"] in ("pass","not_requested")
    data=dict(scene_sha256=digest,passed=passed,format=fmt,geometry=mesh,image=proof,not_checked=untested,
              reconstruction_verified=False,delivery_allowed=False,scope='File and mesh checks only. No reconstruction grade.')
    if report:
        out=Path(report)
        out.parent.mkdir(parents=True,exist_ok=True)
        with out.open("x",encoding="utf8") as f:
            json.dump(data,f,ensure_ascii=False,indent=2,allow_nan=False)
    issues=mesh['issues'][:limit]
    # Include a Khronos example even when application issues fill the output budget.
    messages=fmt.pop("messages",[])
    for severity,key in [(0,'first_error'),(1,'first_warning')]:
        first=next((v for v in messages if v["severity"]==severity),None)
        if first:fmt[key]=first
    mesh["issue_count"]=len(mesh["issues"])
    del mesh["issues"]
    return dict(**data,issues=issues,report=str(report) if report else None)

