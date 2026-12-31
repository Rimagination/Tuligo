"""Compare the previous and current native finish on matched model, camera and light."""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import struct
import subprocess
import tempfile
import time

root = Path(__file__).resolve().parents[1]
lamp = root / "examples/lamp"
parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("--previous-engine", type=Path, required=True)
parser.add_argument("--engine", type=Path, default=root / "dist/native/tuligo-native.exe")
parser.add_argument("--runs", type=int, default=3)
args = parser.parse_args()
if args.runs < 1:
    parser.error("runs must be positive")
os.environ["RAYON_NUM_THREADS"] = "8"
out = args.out.resolve()
out.mkdir()
engines = {"before": args.previous_engine.resolve(), "after": args.engine.resolve()}


def run(version, *cmd):
    start = time.perf_counter()
    proc = subprocess.run([engines[version], *cmd, "--json"], capture_output=True,
                          encoding="utf-8", errors="replace", cwd=root)
    elapsed = time.perf_counter() - start
    if proc.returncode:
        raise RuntimeError(proc.stderr[-600:] + proc.stdout[-1600:])
    return json.loads(proc.stdout)["result"], elapsed


def glazing(path):
    with path.open("rb") as f:
        header = struct.unpack("<4s4I", f.read(20))
        doc = json.loads(f.read(header[3]))
        f.read(8)
        blob = f.read()

    def data(i):
        view = doc["bufferViews"][i]
        start = view.get("byteOffset", 0)
        return blob[start:start + view["byteLength"]]

    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            mat = doc["materials"][prim["material"]]
            if mat["name"] == "Street glazing":
                uv = doc["accessors"][prim["attributes"]["TEXCOORD_0"]]
                pbr = mat["pbrMetallicRoughness"]
                return [mat, data(uv["bufferView"])] + [
                    data(doc["images"][doc["textures"][pbr[ch]["index"]]["source"]]["bufferView"])
                    for ch in ("baseColorTexture", "metallicRoughnessTexture")]
    raise AssertionError("original glazing not found")


source = out / "lamp.glb"
run("after", "model", lamp / "model.json", source)
city = root / "outputs/native-city/compare"
cases = {
    "wood": (source, lamp / "finish-walnut.json", lamp / "finish-grain.json", 144),
    "linen": (source, lamp / "finish-swatch.json", lamp / "finish-linen.json", 48),
}
if (city / "entry/city.glb").exists():
    cases["entry"] = (city / "entry/city.glb", root / "experiments/native_city_finish.json",
                      root / "experiments/native_city_weathering.json", 32)
report = {}
for label, (glb, old, new, spp) in cases.items():
    row = report[label] = {}
    for version in engines:
        folder = out / f"{label}-{version}"
        r, _ = run(version, "bake", glb, old if version == "before" else new, folder)
        assert r["triangles"] == r["output_triangles"]
        if label == "entry":
            assert glazing(glb) == glazing(folder / "model.glb")
            if version == "after":
                assert r["crease_edges"] > 0
        row[version] = dict(bytes=r["bytes"], triangles=r["triangles"], samples_s=[],
                            crease_edges=r.get("crease_edges", 0))
    for i in range(args.runs):
        with tempfile.TemporaryDirectory(dir=out) as work:
            for version in (list(engines) if i % 2 == 0 else reversed(engines)):
                folder = Path(work) / version
                _, secs = run(version, "bake", glb, old if version == "before" else new, folder)
                row[version]["samples_s"].append(secs)
                assert (folder / "model.glb").read_bytes() == (out / f"{label}-{version}/model.glb").read_bytes()
    view = ["--shot", lamp / "shot.json", "--art", lamp / "art.json", "--width", "800", "--height", "750"]
    if label == "entry":
        view = ["--shot", city / "entry/render/shot.json", "--art", city / "day.json",
                "--width", "960", "--height", "600", "--no-floor"]
    def render(version, target):
        model = out / f"{label}-{version}" / "model.glb"
        # One renderer for both baked files. Keep the warm-up images for inspection.
        _, elapsed = run("after", "trace", model, target, "--stream-glb", "--spp", str(spp), *view)
        return elapsed

    for version, record in row.items():
        record["median_s"] = median(record["samples_s"])
        record["warmup_s"] = render(version, out / f"{label}-{version}" / "view")
        record["trace_samples_s"] = []
    for i in range(args.runs):
        with tempfile.TemporaryDirectory(dir=out) as work:
            for version in (list(engines) if i % 2 == 0 else reversed(engines)):
                row[version]["trace_samples_s"].append(render(version, Path(work) / version))
    for record in row.values():
        record["median_trace_s"] = median(record["trace_samples_s"])
    print(label, json.dumps(row), flush=True)
    (out / "timings.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
