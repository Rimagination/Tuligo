"""Midtown A/B test. Run from the repo root with the old and the new native binaries."""
import argparse
import json
import os
import statistics
import struct
import tempfile
from pathlib import Path

import cv2
import numpy as np

from native_facade_assembly_exr import glb_info, pixels, read, run, write


def document(path):
    data = path.read_bytes()
    size, kind = struct.unpack_from("<II", data, 12)
    assert kind == 0x4E4F534A
    return json.loads(data[20:20 + size]), memoryview(data)[28 + size:]


def triangles(path):
    doc, blob = document(path)

    def array(index):
        a = doc["accessors"][index]
        view = doc["bufferViews"][a["bufferView"]]
        dtype = {5126: "<f4", 5125: "<u4"}[a["componentType"]]
        return np.frombuffer(blob, dtype=dtype, offset=view["byteOffset"],
                             count=view["byteLength"] // 4).reshape(a["count"], -1)

    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            pos = array(prim["attributes"]["POSITION"])
            xyz = pos[:, [0, 2, 1]] * [1., -1., 1.]
            index = array(prim["indices"]).reshape(-1, 3)
            assert np.isfinite(xyz).all() and index.max() < len(xyz)
            yield doc["materials"][prim["material"]]["name"], xyz, index


def test_wall(old):
    """Use the two original quads as an independent survey of our test wall."""
    wall = {}
    for material, xyz, _ in triangles(old):
        if material not in ("Street glazing", "Limestone piers"):
            continue
        for q in xyz.reshape(-1, 4, 3):
            if np.linalg.norm(q[0, :2] - [20.47, 40.48]) < 0.03 and q[1, 1] > 58:
                wall[material] = q
    base = wall["Street glazing"]
    top = wall["Limestone piers"]
    assert np.allclose(base[3], top[0])
    u = base[1] - base[0]
    length = np.linalg.norm(u)
    u /= length
    probes = []
    for n, rows, quad in [(18, 1, base), (13, 8, top)]:
        pitch = (quad[3, 2] - quad[0, 2]) / (1 if n == 18 else 18)
        for j in range(rows):
            for i in range(n):
                z = quad[0, 2] + (j + 0.42) * pitch
                # Offset the rays from bars, hardware and triangle diagonals.
                # 3.4% is outside the old projecting fin and within the new 90 mm pier.
                probes.append(((i + 0.34) * length / n, z, (i + 0.034) * length / n))
    return base[0], u, np.array(probes)


def probe_glb(path, wall):
    """Intersect rays along the wall normal directly with exported GLB triangles."""
    origin, axis, probes = wall
    normal = np.cross(axis, [0., 0., 1.])
    nearby = []
    for _, pos, ids in triangles(path):
        relative = pos - origin
        p = np.column_stack((relative @ axis, pos[:, 2], relative @ normal))[ids]
        inside = np.all((p.min(1) <= [39, 47, 0.32]) & (p.max(1) >= [0, 15, -0.32]), axis=1)
        nearby.append(p[inside])
    a, b, c = np.concatenate(nearby).transpose(1, 0, 2)
    ab, ac = b - a, c - a
    det = ab[:, 0] * ac[:, 1] - ab[:, 1] * ac[:, 0]
    ok = abs(det) > 1e-9
    a, ab, ac, det = (v[ok] for v in (a, ab, ac, det))

    def cast(x, z):
        d = [x, z] - a[:, :2]
        s = (d[:, 0] * ac[:, 1] - d[:, 1] * ac[:, 0]) / det
        t = (ab[:, 0] * d[:, 1] - ab[:, 1] * d[:, 0]) / det
        depth = -(a[:, 2] + s * ab[:, 2] + t * ac[:, 2])
        hits = depth[(s >= 0) & (t >= 0) & (s + t <= 1) & (abs(depth) < 0.32)]
        return float(hits.min()) if hits.size else None

    pairs = [(cast(x, z), cast(jamb, z)) for x, z, jamb in probes]
    def stats(ds):
        return dict(clear=ds.count(None),
                    flush=sum(d is not None and abs(d) < 0.001 for d in ds),
                    inset=sum(d is not None and abs(d - 0.22) < 0.001 for d in ds))
    return dict(probes=len(pairs), aperture=stats([a for a, _ in pairs]),
                pier=stats([b for _, b in pairs]), door_depth_m=pairs[9][0],
                depths_m=pairs)


def difference(path, reference):
    a, b = pixels(path), pixels(reference)
    delta = cv2.absdiff(a, b).astype(float) / 65535
    return dict(mae=float(delta.mean()), rmse=float(np.sqrt((delta ** 2).mean())),
                p95=float(np.percentile(delta, 95)))


def camera_spec(shot):
    return {**{k: shot[k] for k in ["eye_m", "target_m", "lens_mm", "sensor_mm"]},
            "width": 960, "height": 600}


def gallery(root, exe, plan, street, art):
    """Exercise the component overrides on one opening on the reference facade."""
    shot = {**street, "eye_m": [3.65, 55.12, 23.38], "target_m": [3.43, 49.59, 24.06],
            "lens_mm": 48}
    camera = write(root / "window.json", shot)
    view = {**camera_spec(shot), "width": 640, "height": 528}
    for style in ["casement", "sash", "picture", "curtain"]:
        detail = {**plan["facade_detail"], "mode": "auto", "view": view, "window": style}
        cfg = write(root / f"plan-{style}.json", {**plan, "facade_detail": detail})
        with tempfile.TemporaryDirectory() as tmp:
            glb = Path(tmp) / "sample.glb"
            run(exe, "geo", cfg, glb)
            run(exe, "trace", glb, root / style, "--width", 640, "--height", 528,
                "--spp", 48, "--shot", camera, "--art", art, "--stream-glb", "--no-floor")


def door_gallery(root, exe, art):
    plan = json.loads(read(root / "plan-entry.json"))
    counts = {}
    for door in ["double", "single", "none"]:
        plan["facade_detail"]["door"] = door
        with tempfile.TemporaryDirectory() as tmp:
            glb = Path(tmp) / "sample.glb"
            config = write(Path(tmp) / "plan.json", plan)
            run(exe, "geo", config, glb)
            counts[door] = document(glb)[0]["extras"]["facade_openings"]
            if door == "double":
                assert glb.read_bytes() == (root / "auto-entry.glb").read_bytes()
            else:
                run(exe, "trace", glb, root / f"door-{door}", "--shot", root / "entry.json",
                    "--art", art, "--width", 960, "--height", 600, "--spp", 32,
                    "--stream-glb", "--no-floor")
    assert counts["double"]["doors"] == counts["single"]["doors"] > 0
    assert counts["none"]["doors"] == 0
    write(root / "door-checks.json", counts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--case", type=Path, default=Path("outputs/aqa-final"))
    args = parser.parse_args()
    os.environ["RAYON_NUM_THREADS"] = "8"
    root = args.out.resolve()
    root.mkdir()
    plan = json.loads(read(args.case / "focus.json"))
    street = json.loads(read(args.case / "street.json"))
    shots = dict(street=street, entry={**street, "eye_m": [2.9, 57.65, 16.64],
                                     "target_m": [2.48, 50.095, 16.82], "lens_mm": 38})
    art = write(root / "day.json", json.loads(read(args.case / "day.json")))
    variants = dict(previous={}, full=dict(mode="openings"),
                    empty=dict(mode="openings", infill="open"))
    for name, shot in shots.items():
        write(root / f"{name}.json", shot)
        variants[name] = dict(mode="auto", view=camera_spec(shot))
    configs = {k: write(root / f"plan-{k}.json", {**plan, "facade_detail":
               {**plan["facade_detail"], **extra}}) for k, extra in variants.items()}
    results = dict(threads=8, spp=32, width=960, height=600, geo={}, samples_s={},
                   median_s={}, diff={}, checks={}, probes={})

    def record(k, t):
        values = results["samples_s"].setdefault(k, [])
        values.append(t)
        results["median_s"][k] = statistics.median(values)

    def save():
        write(root / "results.json", results)
        print(results["median_s"], flush=True)

    def binary(name):
        return args.before if name == "previous" else args.after

    with tempfile.TemporaryDirectory() as folder:
        tmp = Path(folder)
        models = {k: tmp / f"{k}.glb" for k in variants}
        for k, dest in models.items():
            report, _ = run(binary(k), "geo", configs[k], dest)
            info, roofs = glb_info(dest)
            if k == "previous":
                reference = roofs
            else:
                assert roofs == reference
            extras = document(dest)[0]["extras"]
            results["geo"][k] = dict(**info, buildings=len(roofs), bytes=dest.stat().st_size,
                                     triangles=report["triangles"],
                                     cuts=extras.get("facade_openings", {}))
        run(args.after, "geo", configs["previous"], tmp / "legacy.glb")
        checks = results["checks"]
        checks["unchanged_trim_bytes"] = models["previous"].read_bytes() == (tmp / "legacy.glb").read_bytes()
        checks["unchanged_building_ids_heights_and_roof_counts"] = True
        assert checks["unchanged_trim_bytes"]
        print("Models", results["geo"], flush=True)
        wall = test_wall(models["previous"])
        for key, path in models.items():
            probe = probe_glb(path, wall)
            write(root / f"probe-{key}.json", probe)
            results["probes"][key] = {k: v for k, v in probe.items() if k != "depths_m"}
        print("Surface tests", results["probes"], flush=True)
        save()
        for key, state in (("previous", "flush"), ("full", "inset"), ("empty", "clear")):
            probe = results["probes"][key]
            assert probe["aperture"][state] == probe["probes"] == probe["pier"]["flush"]
        # Include both camera-dependent builds. Each variant writes to the same drive.
        order = ["previous", "full", "street", "entry"]
        for i in range(8):
            for j in range(len(order)):
                k = order[(i + j) % len(order)]
                with tempfile.TemporaryDirectory(dir=tmp) as out:
                    report, wall_s = run(binary(k), "geo", configs[k], Path(out) / "geo.glb")
                    assert report["triangles"] == results["geo"][k]["triangles"]
                    record("build_" + k, wall_s)
        save()
        def shoot(name, k, out):
            return run(binary(k), "trace", models[k], out, "--width", 960, "--height", 600,
                       "--spp", 32, "--stream-glb", "--no-floor",
                       "--shot", root / f"{name}.json", "--art", art)

        for name in shots:
            order = ["previous", "full", name]
            for k in order:
                shoot(name, k, root / f"{name}-{k}")
            for i in range(6):
                for j in range(3):
                    k = order[(i + j) % 3]
                    with tempfile.TemporaryDirectory(dir=tmp) as out:
                        _, elapsed = shoot(name, k, Path(out) / "shot")
                        record(f"trace_{name}_{k}", elapsed)
            def frame(k):
                return root / f"{name}-{k}" / "frames/000000.png"
            results["diff"][name] = {k: difference(frame(k), frame("full"))
                                     for k in ("previous", name)}
            save()
        shoot("entry", "empty", root / "entry-empty")
        # Retain the two ready-to-render GLBs. Fixed detail and empty are reproducible.
        for k in shots:
            (root / f"auto-{k}.glb").write_bytes(models[k].read_bytes())
    save()
    gallery(root, args.after, plan, street, art)
    door_gallery(root, args.after, art)


if __name__ == "__main__":
    main()
