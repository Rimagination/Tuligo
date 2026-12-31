"""Compare native city surface settings with matched cameras, geometry LOD and lighting."""
import argparse
import json
import os
from pathlib import Path
import shutil
from statistics import median
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("--engine", type=Path, default=HERE.parent / "dist/native/tuligo-native.exe")
parser.add_argument("--runs", type=int, default=3)
args = parser.parse_args()
if args.runs < 1:
    parser.error("expected at least one run")
os.environ["RAYON_NUM_THREADS"] = "8"
out = args.out.resolve()
out.mkdir()
engine = args.engine.resolve()
project = json.loads((HERE / "native_street_materials.json").read_text(encoding="utf-8"))
for key in ("osm", "dem", "facade_library", "street_materials"):
    project["geo"][key] = (HERE / project["geo"][key]).resolve().as_posix()
views = {
    "ground": project["shot"],
    "street": json.loads((HERE / "native_city.json").read_text(encoding="utf-8"))["shot"],
    "entry": {"eye_m": [2.9, 57.65, 16.64], "target_m": [2.48, 50.095, 16.82], "lens_mm": 38},
}


def invoke(plan, dest, *extra):
    proc = subprocess.run([engine, "city", plan, dest, "--json", *extra], capture_output=True,
                          encoding="utf-8", errors="replace")
    if proc.returncode:
        raise RuntimeError(proc.stderr[-1400:] + proc.stdout[-1400:])
    return json.loads(proc.stdout)["result"]


def check(path, enhanced):
    with path.open("rb") as f:
        magic, version, size, length, _ = struct.unpack("<4s4I", f.read(20))
        assert magic == b"glTF" and version == 2 and size == path.stat().st_size
        doc = json.loads(f.read(length))
    assert all("bufferView" in img for img in doc["images"])
    mats = {m["name"]: m for m in doc["materials"]}
    for name in ("Road", "Pavement", "Path", "Limestone piers", "Street glazing"):
        assert ("normalTexture" in mats[name]) == enhanced
        if enhanced:
            pbr = mats[name]["pbrMetallicRoughness"]
            assert "baseColorTexture" in pbr and "metallicRoughnessTexture" in pbr
    if enhanced:
        assert mats["Pavement"]["normalTexture"] == mats["Path"]["normalTexture"]
    return doc["extras"]["facade_openings"]


report = {}
for label, shot in views.items():
    row = report[label] = {}
    for mode in ("before", "after"):
        key = f"{label}-{mode}"
        geo = project["geo"].copy()
        if mode == "before":
            geo.pop("street_materials")
        (out / f"{key}.json").write_text(json.dumps(dict(project, geo=geo, shot=shot),
                                                    indent=2), encoding="utf-8")
        row[mode] = {"samples": []}
    for i in range(args.runs + 1):
        for mode in (["before", "after"] if i % 2 == 0 else ["after", "before"]):
            key = f"{label}-{mode}"
            stats = row[mode]
            plan = out / f"{key}.json"
            with tempfile.TemporaryDirectory(prefix="tuligo-street-") as folder:
                dest = Path(folder) / "city"
                r = invoke(plan, dest)
                assert not r["reused"] and not (dest / "tileset.json").exists()
                model = r["model"]
                if i == 0:
                    stats.update(bytes=model["bytes"], triangles=model["triangles"],
                                 sha256=model["sha256"], openings=check(dest/"city.glb", mode=="after"))
                    shutil.copyfile(r["png"], out / f"{key}.png")
                    if key == "ground-after":
                        shutil.copyfile(dest / "city.glb", out / "street.glb")
                        hit = invoke(plan, Path(folder) / "reuse", "--previous", dest, "--look", "late")
                        assert hit["reused"] and hit["model"]["sha256"] == model["sha256"]
                        stats["reuse_s"] = hit["model_s"]
                else:
                    assert stats["sha256"] == model["sha256"]
                    stats["samples"].append([r["model_s"],r["render_s"],r["elapsed_s"]])
    for field in ("triangles", "openings"):
        assert row["before"][field] == row["after"][field]
    for mode, stats in row.items():
        stats["median_s"] = dict(zip(("model","render","total"),map(median, zip(*stats["samples"]))))
        print(label, mode, stats["bytes"], stats["triangles"], stats["median_s"], flush=True)
    (out / "timings.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
