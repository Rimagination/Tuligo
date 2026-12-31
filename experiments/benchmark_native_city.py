"""Reproduce the Manhattan stills. Blender is optional and only used for the comparison."""
import argparse
import base64
from copy import deepcopy
import json
import os
from pathlib import Path
from statistics import median
import struct
import subprocess
from time import perf_counter

HERE = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("--engine", type=Path, default=HERE.parent / "dist/native/tuligo-native.exe")
parser.add_argument("--blender", type=Path)
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("--page-only", action="store_true", help="Rebuild the comparison from an existing Blender run")
args = parser.parse_args()
if args.runs < 1:
    parser.error("Use a positive run count")
out = args.out.resolve()


def comparison(medians):
    files = {name: out / name / "render/frames/000000.png"
             for name in ("plain", "street", "plain-entry", "entry", "late")}
    files.update({"cycles": out / "cycles-0.png", "cycles-entry": out / "cycles-entry.png"})
    images = {name: "data:image/png;base64," + base64.b64encode(path.read_bytes()).decode("ascii")
              for name, path in files.items()}
    template = (HERE / "native_city_compare.html").read_text(encoding="utf-8")
    page = template.replace("__IMAGES__", json.dumps(images)).replace("__TIMINGS__", json.dumps(medians))
    (out / "compare.html").write_text(page, encoding="utf-8")


if args.page_only:
    comparison(json.loads((out / "benchmark.json").read_text(encoding="utf-8"))["medians"])
    raise SystemExit(0)
out.mkdir()
os.environ["RAYON_NUM_THREADS"] = "8"
engine = args.engine.resolve()
project = json.loads((HERE / "native_city.json").read_text(encoding="utf-8"))
for key in ("osm", "dem", "facade_library"):
    project["geo"][key] = (HERE / project["geo"][key]).resolve().as_posix()
plain = deepcopy(project)
del plain["geo"]["facade_library"]
entry = dict(project, shot={"eye_m": [2.9, 57.65, 16.64], "target_m": [2.48, 50.095, 16.82], "lens_mm": 38})
configs = {"plain": plain, "street": project, "late": dict(project, look="late"),
           "entry": entry, "plain-entry": dict(plain, shot=entry["shot"])}
for name, obj in configs.items():
    (out / f"{name}.json").write_text(json.dumps(obj, indent=2), encoding="utf-8")


def invoke(cmd):
    start = perf_counter()
    p = subprocess.run(cmd, capture_output=True, encoding="utf-8", errors="replace")
    secs = perf_counter() - start
    if p.returncode:
        raise RuntimeError(f"{cmd}\n{p.stdout[-1400:]}\n{p.stderr[-1400:]}")
    return p.stdout, secs


def document(path):
    with path.open("rb") as glb:
        header = struct.unpack("<4s4I", glb.read(20))
        assert header[0] == b"glTF" and header[2] == path.stat().st_size
        return json.loads(glb.read(header[3]))


def build(label, folder, previous=None):
    cmd = [engine, "city", out / f"{label}.json", out / folder, "--json"]
    if previous:
        cmd.extend(["--previous", out / previous])
    stdout, wall = invoke(cmd)
    result = json.loads(stdout)["result"]
    assert result["reused"] == (label == "late")
    assert Path(result["png"]).is_file()
    assert not (out / folder / "tileset.json").exists()
    assert not (out / folder / "render/Plant.glb").exists()
    model = result["model"]
    doc = document(out / folder / "city.glb")
    assert all("bufferView" in im for im in doc["images"])
    mapped = [m for m in doc["materials"] if "metallicRoughnessTexture" in m["pbrMetallicRoughness"]]
    assert len(mapped) == (0 if label.startswith("plain") else 7)
    return dict(wall_s=wall, model_s=result["model_s"], render_s=result["render_s"],
                triangles=model["triangles"], bytes=model["bytes"], hash=model["sha256"],
                openings=doc["extras"]["facade_openings"])


def render_native(folder):
    settings = json.loads((out / "street/render/project.json").read_text(encoding="utf-8"))
    art = out / "day.json"
    art.write_text(json.dumps(settings["art"]), encoding="utf-8")
    stdout, elapsed = invoke([engine, "trace", out / "street/city.glb", out / folder,
        "--shot", out / "street/render/shot.json", "--art", art, "--no-floor", "--stream-glb",
        "--width", str(settings["width"]), "--height", str(settings["height"]),
        "--spp", str(settings["spp"]), "--json"])
    assert json.loads(stdout)["ok"]
    return dict(wall_s=elapsed)


def cycles(folder, camera="street"):
    stdout, wall = invoke([args.blender.resolve(), "-b", "--factory-startup", "--python-exit-code", "1",
        "-P", HERE / "native_city_cycles.py", "--", out / camera, out / f"{folder}.png"])
    (out / f"{folder}.log").write_text(stdout, encoding="utf-8")
    result = json.loads(next(line[13:] for line in stdout.splitlines() if line.startswith("CITY_METRICS ")))
    assert result["triangles"] == runs[camera][0]["triangles"]
    return dict(result, wall_s=wall)


runs = {}
for name in ("plain", "street", "late"):
    runs[name] = [build(name, name, "street" if name == "late" else None)]
assert runs["late"][0]["hash"] == runs["street"][0]["hash"]
runs["entry"] = [build("entry", "entry", "street")]
runs["plain-entry"] = [build("plain-entry", "plain-entry")]
for name in ("street", "entry"):
    old = "plain" if name == "street" else "plain-entry"
    assert runs[name][0]["openings"] == runs[old][0]["openings"]
    a, b = [document(out / key / "city.glb")["extras"]["buildings"] for key in (old, name)]
    assert len(a) == len(b)
    for x, y in zip(a, b):
        x.pop("inferred_trim_pieces", None)
        y.pop("inferred_trim_pieces", None)
        assert x == y
render_native("warm-native")
if args.blender:
    cycles("warm-cycles")
    cycles("cycles-entry", "entry")

# Only include the following interleaved new-process launches in the medians.
samples = {k: [] for k in ("plain", "street", "late", "trace")}
if args.blender:
    samples["cycles"] = []
for i in range(args.runs):
    keys = list(samples)
    for name in (keys if i % 2 == 0 else reversed(keys)):
        folder = f"{name}-{i}"
        if name == "trace":
            record = render_native(folder)
        elif name == "cycles":
            record = cycles(folder)
        else:
            record = build(name, folder, "street" if name == "late" else None)
            assert record["hash"] == runs[name][0]["hash"]
        samples[name].append(record)
        print(folder, round(record["wall_s"], 3), flush=True)

summary = {key: {metric: median(row[metric] for row in rows)
                 for metric in rows[0] if metric.endswith("_s")} for key, rows in samples.items()}
report = dict(samples=samples, medians=summary, examples=runs)
(out / "benchmark.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
if args.blender:
    comparison(summary)
print(json.dumps(summary, indent=2))
