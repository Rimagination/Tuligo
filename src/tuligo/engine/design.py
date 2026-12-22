"""Architectural studies. Rust solves geometry, Python locks inputs and verifies exports."""
from collections import Counter
import json
import math
from pathlib import Path
import shutil
import subprocess
import tempfile

import numpy as np

from .. import batch
from . import aec_release, iterate, proof
from .delivery import label_name, write
from .design_report import write_review
from .glb import read_glb
from .studio import digest, read


def _vector(v):
    if not isinstance(v, list) or len(v) != 3 or not all(map(iterate.finite, v)):
        raise ValueError("Expected three finite XYZ coordinates in metres")
    return v


def _names(values, active):
    if (not isinstance(values, list) or not all(isinstance(k, str) and k in active for k in values)
            or len(set(values)) != len(values)):
        raise ValueError(f"Expected unique active mesh names: {values}")
    return set(values)


def _variants(items, active, locked):
    if not isinstance(items, list):
        raise ValueError("variants must be a list")
    known = {"base"}
    result = [{"id": "base", "from": "base", "edits": []}]
    for item in items:
        batch._keys(item, "id from edits")
        name = label_name(item["id"])
        parent = item.get("from", "base")
        if parent not in known or name.casefold() in {k.casefold() for k in known}:
            raise ValueError("Use distinct variant IDs and only earlier parents")
        ops = item["edits"]
        if not isinstance(ops, list) or not ops:
            raise ValueError("Expected nonempty edits")
        touched, targets = set(), set()
        for op in ops:
            if not isinstance(op, dict):
                raise ValueError("Expected edit object")
            nodes = _names(op["nodes"], active)
            if not nodes or nodes & (locked | touched):
                raise ValueError(f"Empty, locked or repeated selection: {op['nodes']}")
            touched.update(nodes)
            if "restore" in op:
                batch._keys(op, "nodes restore")
                if op["restore"] not in known:
                    raise ValueError("Restore needs an earlier version")
            elif "move_m" in op:
                batch._keys(op, "nodes move_m")
                _vector(op["move_m"])
            else:
                batch._keys(op, "nodes axis edge extend_m size_m align_to")
                if op.get("axis") not in ("x", "y", "z") or op.get("edge") not in ("min", "max"):
                    raise ValueError("Use axis x/y/z and moving edge min/max")
                dims = {"size_m", "extend_m"} & op.keys()
                if (len(dims) > 1 or not (dims or "align_to" in op)
                        or any(not iterate.finite(op[k]) for k in dims)):
                    raise ValueError("Use one finite size_m or extend_m, and/or align_to")
                if "align_to" in op:
                    targets.update(_names([op["align_to"]], active))
        if targets & touched:
            raise ValueError("An alignment reference must stay fixed in that revision")
        known.add(name)
        result.append({**item, "from": parent})
    return result


def _sights(items, active, jobs):
    if not isinstance(items, dict):
        raise ValueError("sights must be an object")
    result = {}
    for name, item in items.items():
        label_name(name)
        batch._keys(item, "eye_m view target_m u_m v_m cols rows ignore")
        if ("eye_m" in item) == ("view" in item):
            raise ValueError("Select exactly one of eye_m or view")
        spec = {"cols": 1, "rows": 1, "ignore": [], **item}
        if "view" in item:
            if item["view"] not in jobs:
                raise ValueError("Unknown sight camera: " + item["view"])
            job = jobs[item["view"]]
            spec["shot"] = job["shot"]
            spec["eye_m"] = job["shot"]["eye_m"]
            spec["ratio"] = math.floor(job["width"] * job["shot"]["height_ratio"] + .5) / job["width"]
        _vector(spec["eye_m"])
        _vector(spec["target_m"])
        _names(spec["ignore"], active)
        nx, ny = spec["cols"], spec["rows"]
        if type(nx) is not int or type(ny) is not int or min(nx, ny) < 1 or nx*ny > 4096:
            raise ValueError("Use 1..4096 sight samples")
        spans = []
        for key, count in (("u_m", nx), ("v_m", ny)):
            if count > 1:
                spans.append(_vector(spec[key]))
            elif key in spec:
                raise ValueError(f"{key} requires at least two cells")
        if spans and np.linalg.matrix_rank(spans) != len(spans):
            raise ValueError("Use independent, nonzero sample spans")
        result[name] = spec
    return result


def _measure(path):
    """Independent double-precision GLB reader. Keep bounds only, even for full scenes."""
    boxes = {}

    def add(buf, i, pi, prim, m, faces, tri):
        name = buf.doc['nodes'][i].get("name")
        if not name:
            raise ValueError("Design requires named active meshes")
        pos = buf.doc["accessors"][prim["attributes"]["POSITION"]]
        if pos["componentType"] != 5126 or pos.get("normalized"):
            raise ValueError("Use float POSITION data")
        if "indices" in prim:
            acc = buf.doc["accessors"][prim["indices"]]
            if "byteStride" in buf.doc["bufferViews"][acc["bufferView"]]:
                raise ValueError("Bake strided indices before native editing")
        box = np.stack((tri.min((0, 1)), tri.max((0, 1))))
        if name in boxes:
            box[0] = np.minimum(box[0], boxes[name][0])
            box[1] = np.maximum(box[1], boxes[name][1])
        boxes[name] = box

    read_glb(path, primitive=add, retain=False)
    return boxes


def _verify(rows, study, work, original, boxes):
    binary = iterate.binary_digest(work/"model-0000.glb")
    history, transforms = {}, {}
    for i, (row, spec) in enumerate(zip(rows, study["variants"], strict=True)):
        if (row["id"], row["from"], row["model"]) != (spec["id"], spec["from"], f"model-{i:04}.glb"):
            raise ValueError("Unexpected native output")
        path = work/row["model"]
        prev = history.get(row["from"], boxes)
        current = _measure(path) if i else boxes
        iterate.verify_export(original, binary, row["nodes"], path)
        parent_nodes = transforms.get(spec["from"], {})
        changed = {n for n in parent_nodes.keys() | row["nodes"].keys() if parent_nodes.get(n) != row["nodes"].get(n)}
        allowed = {n for op in spec["edits"] for n in op["nodes"]}
        if (not changed <= allowed or current.keys() != boxes.keys() or
                any(not np.array_equal(current[n], prev[n]) for n in current.keys() - allowed)):
            raise ValueError("Unexpected changes outside the edit selection")
        for op, log in zip(spec["edits"], row["changes"], strict=True):
            names = op["nodes"]
            if "restore" in op:
                if any(not np.array_equal(current[n], history[op["restore"]][n]) or
                       row["nodes"].get(n) != transforms[op["restore"]].get(n) for n in names):
                    raise ValueError("Restore mismatch")
                continue
            points = np.concatenate([prev[n] for n in names])
            lo, hi = points.min(0), points.max(0)
            expected = {n: prev[n].copy() for n in names}
            if "move_m" in op:
                for n in names:
                    expected[n] += op["move_m"]
            else:
                axis = "xyz".index(op["axis"])
                edge = int(op["edge"] == "max")
                anchor = (lo, hi)[1-edge][axis]
                span = hi[axis] - lo[axis]
                size = op.get("size_m", span + op.get("extend_m", 0))
                if "align_to" in op:
                    size = abs(prev[op["align_to"]][edge, axis] - anchor)
                for n in names:
                    expected[n][:, axis] = anchor + (prev[n][:, axis] - anchor) * size / span
            error = max(float(np.max(abs(current[n]-expected[n]))) for n in names)
            if error > study["tolerance_m"]:
                raise ValueError(f"Independent GLB check failed for {names}: {error} m")
            log["max_export_error_m"] = error
        history[row["id"]] = current
        transforms[row["id"]] = row["nodes"]
        row.update(verified=True, sha256=digest(path), changed=sorted(changed))


def _native(work, study, runtime):
    env = proof.environment(proof.options([str(work)]))
    env.update(CARGO_NET_OFFLINE="true", CARGO_BUILD_JOBS="1", CARGO_PROFILE_RELEASE_DEBUG="0")
    program, _, _ = runtime.prepare(env, False, device=False)
    exe = aec_release.executable(*program, "waterframe")
    study["runtime_sha256"] = digest(exe)
    write(work/"study.json", study)
    proc = subprocess.run([exe, "--design", "model-0000.glb", "study.json"],
                          cwd=work, env=env, capture_output=True)
    if proc.returncode:
        raise ValueError(proc.stderr.decode("utf8", errors="replace").strip()[:900])
    return json.loads(proc.stdout)


def run(plan, folder, *, render=False, width=None, spp=None):
    plan = Path(plan).resolve(strict=True)
    root = Path(folder).resolve()
    if root.exists():
        raise FileExistsError(root)
    cfg = read(plan)
    tol = cfg.pop("tolerance_m", .0001)
    if not iterate.finite(tol) or not 0 < tol <= .01:
        raise ValueError("Use tolerance_m in (0, 0.01]")
    locked = cfg.pop("locked", [])
    variants = cfg.pop("variants", [])
    sights = cfg.pop("sights", {})
    cfg.setdefault("views", {})
    scene, assets, request = batch.resolve_request(cfg, plan.parent, None, width, spp, allow_empty=True)
    if assets:
        raise ValueError("Include context in the source GLB for geometric analysis")
    jobs = request["views"]
    if render and not jobs:
        raise ValueError("--render requires named views")
    if not (variants or sights or jobs):
        raise ValueError("Specify variants, sights or views")
    root.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root.parent, prefix=".design-") as tmp:
        work = Path(tmp)
        base = work/"model-0000.glb"
        shutil.copyfile(scene, base)
        if digest(base) != request["scene_sha256"]:
            raise ValueError("Source changed before study")
        doc = iterate.metadata(base)
        boxes = _measure(base)
        active = set(boxes)
        counts = Counter(n.get("name") for n in doc["nodes"])
        if any(counts[k] != 1 for k in active):
            raise ValueError("Ambiguous node names")
        edits = _variants(variants, active, _names(locked, active))
        study = dict(schema=1, tolerance_m=tol, locked=locked, variants=edits,
                     sights=_sights(sights, active, jobs), request=request)
        runtime = proof.Runtime(offline=True)
        rows = _native(work, study, runtime)
        _verify(rows, study, work, doc, boxes)
        for row in rows:
            if jobs:
                row["batch"] = "batch-" + row["id"] + ".json"
                write(work/row["batch"], dict(scene=row["model"], sha256=row["sha256"],
                      preset=request["preset"], art=request["art"], views=jobs, no_floor=request["no_floor"]))
        if digest(scene) != request["scene_sha256"] or rows[0]["sha256"] != request["scene_sha256"]:
            raise ValueError("Source changed during study")
        root.mkdir()
        for file in work.iterdir():
            file.rename(root/file.name)
    renders = {}
    if render:
        for row in rows:
            renders[row["id"]] = batch.run(root/row["batch"], root/("render-"+row["id"]), _runtime=runtime)
    summary = dict(schema=1, source=str(scene), source_sha256=request["scene_sha256"],
                   versions=len(rows), cameras=len(jobs), sights=len(sights), parts=len(boxes),
                   renders=sum(r["verified"] for r in renders.values()),
                   review_required=any(r["review_required"] for r in renders.values()),
                   warnings=sorted({w for r in renders.values() for w in r["warnings"]}),
                   delivery_allowed=False, visual_review_required=True, reconstruction_verified=False)
    report = root/"design.json"
    record = dict(summary, study=study, variants=rows, batches=renders)
    write(report, record)
    return dict(summary, report=str(report), review=write_review(root, record),
                failures={k:r["first_failure"] for k,r in renders.items() if r.get("first_failure")},
                visibility={r["id"]:{k:[s["visible"],s["total"]] for k,s in r["sights"].items()} for r in rows})

