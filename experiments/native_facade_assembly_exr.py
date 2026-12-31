"""Paired measurements of native assembly, Midtown detailing and offline EXR reuse.
Run from the repository root. Inputs are the lamp example and the local Midtown dataset.
Use a separate, new output directory for each invocation.
"""
import argparse
import json
import os
import platform
import statistics
import struct
import subprocess
import tempfile
import time
from pathlib import Path
import cv2
import numpy as np


def read(path):
    return path.read_bytes().decode("utf-8-sig")


def write(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2), encoding="utf-8")
    return path


def run(exe, *args, code=0):
    t = time.perf_counter()
    proc = subprocess.run([exe, *map(str, args), "--json"], capture_output=True)
    elapsed = time.perf_counter() - t
    if proc.returncode != code:
        raise RuntimeError((proc.args, proc.returncode, proc.stdout[-1000:], proc.stderr[-1000:]))
    return json.loads(proc.stdout)["result"], elapsed


def pixels(path):
    image = cv2.imread(str(path), cv2.IMREAD_UNCHANGED)
    assert image is not None and image.dtype == np.uint16
    return image


def compare(a, b):
    x, y = pixels(a), pixels(b)
    diff = cv2.absdiff(x, y)
    return dict(max16=int(diff.max()), mae16=float(diff.mean()),
                changed_pixels=int(np.count_nonzero(diff.any(axis=2))))


def glb_info(path):
    with path.open("rb") as fp:
        fp.seek(12)
        size, kind = struct.unpack("<II", fp.read(8))
        assert kind == 0x4E4F534A
        doc = json.loads(fp.read(size))
    extras = doc["extras"]
    return dict(trim=extras.get("inferred_trim_pieces", 0),
                decorated=sum("inferred_trim_pieces" in x for x in extras["buildings"]),
                materials=len(doc["materials"])), [
                    (x["osm_id"], x["height_m"], x["height_source"], x["roof_triangles"])
                    for x in extras["buildings"]]


def contact_timing(root, before, interim, after):
    """Compare size rules, unpruned assembly and pruned assembly on identical GLBs."""
    variants = {exe.parent.name: exe for exe in (before, interim, after)}
    if len(variants) != 3:
        raise ValueError("Use separate, distinct directory names for each build")
    names = list(variants)
    data = dict(variants=names, seconds={}, median_s={})
    for name in ("lamp", "moved"):
        samples = data["seconds"][name] = {key: [] for key in names}
        reference = json.loads(read(root / f"{name}-after.json"))["assembly"]
        for rep in range(17):
            for j in range(3):
                key = names[(rep + j) % 3]
                extra = [] if variants[key] == before else ["--assembly"]
                report, wall = run(variants[key], "inspect", root / f"{name}.glb",
                                   "examples/lamp/rules.json", *extra,
                                   code=2 if extra and name == "moved" else 0)
                if extra:
                    for field in ("pairs", "ungrounded_components", "crossing_pairs", "review_required"):
                        assert report["assembly"][field] == reference[field]
                if rep >= 2:
                    samples[key].append(wall)
        data["median_s"][name] = {k: statistics.median(v) for k, v in samples.items()}
    write(root / "contact-timing.json", data)


def render_seams(root, after):
    shot = write(root / "seam.json", dict(eye_m=[0.1, -0.28, 0.202],
                 target_m=[0, 0, 0.207], sensor_mm=36, lens_mm=90))
    for name in ("lamp", "moved"):
        run(after, "trace", root / f"{name}.glb", root / f"{name}-close",
            "--shot", shot, "--art", "examples/lamp/art.json", "--width", 640,
            "--height", 336, "--spp", 48, "--stream-glb")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("before", type=Path)
    ap.add_argument("after", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--plan", type=Path, default=Path("outputs/geo-midtown/midtown-v2.json"))
    ap.add_argument("--interim", type=Path, help="Optional first build before BVH pruning")
    a = ap.parse_args()
    before, after = a.before.resolve(), a.after.resolve()
    root = a.output.resolve()
    root.mkdir()
    os.environ["RAYON_NUM_THREADS"] = "8"
    results = dict(before=str(before), after=str(after), threads=8, python=platform.python_version(),
                   opencv=cv2.__version__, numpy=np.__version__, timing={}, samples={})

    def record(name, elapsed):
        results["samples"].setdefault(name, []).append(elapsed)
        results["timing"][name] = statistics.median(results["samples"][name])

    def checkpoint():
        write(root / "results.json", results)
        print(results["timing"], flush=True)

    rules = Path("examples/lamp/rules.json")
    original = json.loads(read(Path("examples/lamp/model.json")))
    for name, shift in (("lamp", 0), ("moved", 0.005)):
        ring = next(x for x in original["parts"] if x["name"] == "Collar")
        ring["origin"][2] = round(0.204 + shift, 6)
        model = write(root / (name + ".json"), original)
        glb = root / (name + ".glb")
        run(before, "model", model, glb)
        for rep in range(8):
            for key in (["before", "after"] if rep % 2 == 0 else ["after", "before"]):
                extra = ["--assembly"] if key == "after" else []
                report, wall = run(after if extra else before, "inspect", glb, rules, *extra,
                                   code=2 if extra and shift else 0)
                assert report["summary"]["counts"]["match"] == 4
                if extra:
                    assert report["review_required"] == bool(shift)
                    assert report["assembly"]["crossing_pairs"] == int(bool(shift))
                    if shift:
                        assert abs(max(x["gap_m"] for x in report["assembly"]["pairs"]) - shift) < 1e-6
                if rep == 0:
                    write(root / f"{name}-{key}.json", report)
                else:
                    record(name + "_" + key, wall)
    checkpoint()

    plan = json.loads(read(a.plan))
    for key in ("osm", "dem"):
        plan[key] = str((a.plan.parent / plan[key]).resolve())
    for label, radius in (("base", None), ("focus", 60), ("wide", 130)):
        if radius:
            plan["facade_detail"] = dict(center=[-73.9756, 40.76530], radius_m=radius, rows=8)
        write(root / (label + ".json"), plan)
    cases = ["base", "focus", "wide"]
    results["geo"] = {}
    for rep in range(6):
        for j in range(3):
            label = cases[(j + rep) % 3]
            exe = before if label == "base" else after
            with tempfile.TemporaryDirectory(dir=root) as temp:
                target = root if rep == 0 and label != "wide" else Path(temp)
                glb = target / (label + ".glb")
                report, wall = run(exe, "geo", root / (label + ".json"), glb)
                if rep == 0:
                    info, roofs = glb_info(glb)
                    if label == "base":
                        reference = roofs
                    else:
                        assert roofs == reference
                    results["geo"][label] = dict(**info, triangles=report["triangles"],
                                                  bytes=report["bytes"], buildings=len(roofs))
                else:
                    record("geo_" + label, wall)
                    record("write_" + label, report["build_write_s"])
    checkpoint()
    shot = write(root / "street.json", dict(eye_m=[-8, 69, 22], target_m=[2.9, 49.6, 24.7],
                 lens_mm=34, sensor_mm=36, azimuth_deg=120, elevation_deg=32))
    art = dict(glb_materials=True, exposure=0.90, direct=7, fill=1.5, haze=0.0001,
               bloom=0.025, sky=1, sun_angle=1.4)
    day = write(root / "day.json", art)
    change = dict(exposure=0.58, saturation=0.82, contrast=1.08)
    post = write(root / "post.json", change)
    reset = write(root / "reset.json", {})
    edited = write(root / "edited.json", {**art, **change})
    args = ["--width", 960, "--height", 600, "--shot", shot, "--stream-glb",
            "--no-floor", "--spp", 32]
    results["render"] = dict(width=960, height=600, spp=32)
    for rep in range(4):
        order = ["old", "new", "master", "retrace"]
        if rep % 2:
            order.reverse()
        for label in order:
            with tempfile.TemporaryDirectory(dir=root) as temp:
                target = (root if rep == 0 else Path(temp)) / label
                glb = root / ("base.glb" if label == "old" else "focus.glb")
                extra = ["--exr"] if label == "master" else []
                report, wall = run(after if label in ("new", "master") else before,
                                   "trace", glb, target, *args, "--art",
                                   edited if label == "retrace" else day, *extra)
                if rep:
                    record("trace_" + label, wall)
                if label == "master":
                    results["render"]["exr_bytes"] = report["exr"]["bytes"]
                    if rep:
                        record("exr_write", json.loads(read(target / "frames/000000.json"))["exr_s"])
        for src in (reset, post):
            with tempfile.TemporaryDirectory(dir=root) as temp:
                path = (root if rep == 0 else Path(temp)) / (src.stem + ".png")
                report, wall = run(after, "develop", root / "master", src, path)
                assert report["traced_pixels"] == 0
                if rep:
                    record("develop_" + src.stem, wall)
        checkpoint()
    frame = lambda label: root / label / "frames/000000.png"
    results["diff"] = {
        "geometry": compare(frame("old"), frame("new")),
        "export": compare(frame("new"), frame("master")),
        "reset": compare(frame("master"), root / "reset.png"),
        "post": compare(frame("retrace"), root / "post.png"),
    }
    checkpoint()
    assert results["diff"]["reset"]["max16"] == 0
    if a.interim:
        contact_timing(root, before, a.interim.resolve(), after)
    render_seams(root, after)


if __name__ == "__main__":
    main()
