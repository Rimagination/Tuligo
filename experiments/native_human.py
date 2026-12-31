"""Reproduce the walk/human comparison. Run with --out NEW_DIRECTORY."""
import argparse
import json
import os
import shutil
import statistics
import subprocess
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter

ROOT = Path(__file__).resolve().parents[1]
WALK = ROOT / "src/tuligo/engine/runtime/src/native/walk.json"
SAMPLE = 64


def write(path, obj):
    path.write_text(json.dumps(obj, indent=2) + "\n", encoding="utf8")
    return path


def call(*args):
    start = perf_counter()
    p = subprocess.run([EXE, *map(str, args), "--json"], capture_output=True)
    elapsed = (perf_counter() - start) * 1000
    if p.returncode:
        raise RuntimeError((args, p.stderr[-300:], p.stdout[-300:]))
    return json.loads(p.stdout.splitlines()[-1])["result"], round(elapsed, 3)


def resident(glb):
    # Compare identical edits to the same existing garment geometry.
    with subprocess.Popen([EXE, "session", glb], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        def send(command):
            proc.stdin.write((json.dumps(command) + "\n").encode())
            proc.stdin.flush()
            r = json.loads(proc.stdout.readline())
            if not r["ok"]:
                raise RuntimeError(r)
            return r["result"]
        try:
            send(dict(cmd="apply", nodes=[dict(id="width", op="scale", primitive="Jacket", factor=[1, 1, 1])]))
            times = []
            for amount in [1.03, .99, 1.01, .98, 1.]:
                start = perf_counter()
                info = send(dict(cmd="set", id="width", params={"factor": [amount, amount, 1]}))
                times.append(round((perf_counter() - start) * 1000, 4))
                assert len(info["changed_primitives"]) == 1
            return times
        finally:
            proc.stdin.close()


def frame(src, shot, art, dest):
    with TemporaryDirectory() as tmp:
        d = Path(tmp)
        _, ms = call("trace", src, d / "frame", "--art", write(d / "art.json", art),
                     "--shot", write(d / "shot.json", shot), "--width", 640, "--height", 512,
                     "--stream-glb", "--spp", SAMPLE)
        if dest:
            shutil.copyfile(d / "frame/frames/000000.png", dest)
        return ms


def turn(eye, target, lens):
    return dict(eye_m=eye, target_m=target, lens_mm=lens, sensor_mm=36, height_ratio=.8)


def profile(job, tag, dest, trial, row):
    with TemporaryDirectory() as tmp:
        d = Path(tmp)
        mesh = d / "static.glb"
        src = write(d / "model.json", job["model"])
        report, ms = call("model", src, mesh)
        row["model_ms"].append(ms)
        row["static_bytes"] = mesh.stat().st_size
        row["triangles"] = report["triangles"]
        row["edit_ms"].extend(resident(mesh))
        result, ms = call("rig", write(d / "job.json", job), d / "rig", "--frame", 10)
        assert result["sole_check"]["passed"]
        row["rig_ms"].append(ms)
        row["bones"] = len(result["bones"])
        row["sole_check"] = result["sole_check"]
        row["frames"] = result["frames"]
        row["leg_error_m"] = result["gait"]["max_leg_length_error_m"]
        shot = turn([2.41, -3.8, 1.14], [.16, 0, .9], 52)
        ms = frame(d / "rig/Pose.glb", shot, job["art"], dest / f"{tag}-walk.png" if not trial else None)
        row["trace_ms"].append(ms)
        if trial == 0 and tag == "after":
            shutil.copyfile(d / "rig/Rig.glb", dest / "gentleman-rig.glb")
            shutil.copyfile(mesh, dest / "gentleman.glb")
        print(tag, trial + 1, row["model_ms"][-1], row["rig_ms"][-1], ms, flush=True)


def fingers():
    return {f"finger{digit}-{segment}.L":{"rotation_deg":[angle,0,0]}
            for digit in [2,3,4,5] for segment,angle in enumerate((27+2*digit,49,24),1)}


def closeups(before, after, dest):
    art = deepcopy(before["art"])
    for mat in art["pbr"].values():
        if mat.get("projection") == "uv0":
            mat.pop("projection")
    face = turn([.78, -.35, 1.596], [.025, 0, 1.637], 58)
    hand = turn([.306, -.85, .843], [.033, -.25, .85], 67)
    for tag, job in (("before", before), ("after", after)):
        with TemporaryDirectory() as tmp:
            d = Path(tmp)
            mesh = d / "static.glb"
            call("model", write(d / "model.json", job["model"]), mesh)
            frame(mesh, face, art, dest / f"{tag}-suit.png")
            frame(mesh, hand, art, dest / f"{tag}-hand.png")
            head = deepcopy(job["model"])
            if tag == "before":
                hide = ("Rim", "Glasses", "Tint", "Bridge", "Whisker", "Brim", "Homburg", "Ribbon")
                head["parts"] = [p for p in head["parts"] if not p["name"].startswith(hide)]
            else:
                head["human"]["accessories"] = False
            call("model", write(d / "head.json", head), d / "head.glb")
            frame(d / "head.glb", face, art, dest / f"{tag}-face.png")
    job = deepcopy(after)
    job["video"] = dict(fps=24, keyframes=[dict(frame=0, joints={k: dict(rotation_deg=[0, 0, 0]) for k in fingers()}), dict(frame=12, joints=fingers())])
    with TemporaryDirectory() as tmp:
        d = Path(tmp)
        call("rig", write(dest / "grip.json", job), d / "pose", "--frame", 12)
        frame(d / "pose/Pose.glb", hand, art, dest / "grip.png")
        shutil.copyfile(d / "pose/Rig.glb", dest / "grip.glb")


def sport(after, dest):
    job = deepcopy(after)
    job["model"]["human"] = dict(outfit="sport", height_m=1.95, heads=7.5, build=1.10)
    with TemporaryDirectory() as tmp:
        d = Path(tmp)
        r, _ = call("rig", write(dest / "sport.json", job), d / "pose", "--frame", 10)
        assert r["sole_check"]["passed"]
        eye = turn([2.41, -3.8, 1.14], [.18, 0, .95], 52)
        frame(d / "pose/Pose.glb", eye, dict(glb_materials=True, exposure=.7, fill=.48), dest / "sport.png")
        shutil.copyfile(d / "pose/Rig.glb", dest / "sport.glb")
        return r["sole_check"]


def main(dest):
    before = json.loads(WALK.read_bytes())
    after = call("example", "--human")[0]
    after["model"]["human"]["accessories"] = True
    dest.mkdir(parents=True)
    write(dest / "gentleman.json", after)
    write(dest / "model.json", after["model"])
    cases = [("before", before), ("after", after)]
    metrics = {k: dict(model_ms=[], rig_ms=[], trace_ms=[], edit_ms=[]) for k, _ in cases}
    for trial in range(3):
        for tag, job in (cases if trial % 2 == 0 else cases[::-1]):
            profile(job, tag, dest, trial, metrics[tag])
    for row in metrics.values():
        row["median"] = {k: statistics.median(t) for k, t in row.items() if k.endswith("_ms")}
    write(dest / "results.json", metrics)
    closeups(before, after, dest)
    metrics["sport_soles"] = sport(after, dest)
    write(dest / "results.json", metrics)
    page = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
    (dest / "index.html").write_text(page.replace("__RESULTS__", json.dumps(metrics)), encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=ROOT / "dist/native/tuligo-native.exe")
    args = parser.parse_args()
    EXE = args.exe.resolve()
    os.environ["RAYON_NUM_THREADS"] = "6"
    main(args.out)
