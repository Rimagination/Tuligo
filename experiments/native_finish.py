"""Compare plain, automatic and swatch-fitted finishes at a fixed camera."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

root = Path(__file__).resolve().parents[1]
lamp = root / "examples/lamp"
args = argparse.ArgumentParser()
args.add_argument("out", type=Path)
args.add_argument("--engine", type=Path, default=root / "dist/native/tuligo-native.exe")
args.add_argument("--runs", type=int, default=3)
options = args.parse_args()
if options.runs < 1:
    args.error("runs must be positive")
os.environ["RAYON_NUM_THREADS"] = "8"
out = options.out.resolve()
out.mkdir()
model = out / "lamp.glb"


def run(*cmd):
    start = time.perf_counter()
    proc = subprocess.run([options.engine.resolve(), *cmd, "--json"], capture_output=True,
                          encoding="utf-8", errors="replace")
    elapsed = time.perf_counter() - start
    if proc.returncode:
        raise RuntimeError(proc.stderr[-500:] + proc.stdout[-1000:])
    return json.loads(proc.stdout)["result"], elapsed


def render(glb, name):
    report, elapsed = run("trace", glb, out / name, "--shot", lamp / "shot.json",
                          "--art", lamp / "art.json", "--stream-glb",
                          "--width", "800", "--height", "750", "--spp", "48")
    assert (out / name / report["first_png"]).exists()
    return elapsed


def bake(name, directory, previous=None):
    flags = ["--previous", previous] if previous else []
    report, elapsed = run("bake", model, lamp / name, directory, *flags)
    assert report["triangles"] == report["output_triangles"] == source["triangles"]
    assert report["surface_cache"]["layout_reused"] == bool(previous)
    return report, elapsed


source, _ = run("model", lamp / "model.json", model)
auto, _ = bake("finish.json", out / "auto")
fitted, _ = bake("finish-swatch.json", out / "swatch", out / "auto")
assert fitted["surface_cache"]["shaded"] == ["Vermilion"]
fit = fitted["finish"]["Vermilion"]["fit"]
assert fit["quantile_rmse_after"] < fit["quantile_rmse_before"]
times = {"fresh": [], "reuse": []}
for i in range(options.runs):
    with tempfile.TemporaryDirectory(prefix="native-finish-", dir=out) as scratch:
        for mode in (("fresh", "reuse") if i % 2 == 0 else ("reuse", "fresh")):
            folder = Path(scratch) / mode
            _, elapsed = bake("finish-swatch.json", folder, out / "auto" if mode == "reuse" else None)
            times[mode].append(elapsed)
            for filename in ("model.glb", "basecolor.png", "normal.png", "mr.png"):
                assert (folder / filename).read_bytes() == (out / "swatch" / filename).read_bytes()

renders = {name: render(glb, name + "-view") for name, glb in (
    ("plain", model), ("auto", out / "auto/model.glb"), ("swatch", out / "swatch/model.glb"))}
report = {"seconds": times, "median_s": {k: statistics.median(v) for k, v in times.items()},
          "triangles": source["triangles"], "glb_bytes": [model.stat().st_size, auto["bytes"], fitted["bytes"]],
          "fit": fit, "cache": fitted["surface_cache"], "render_once_s": renders}
(out / "benchmark.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
print(json.dumps(report, indent=2))
