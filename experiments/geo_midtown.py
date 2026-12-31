"""Compare exported roofs with NYC Open Data and time single-format exports.

Run on the local snapshot described in docs/guides/native-geo.md.
Optional Python analysis only. No network requests or installation at runtime.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import statistics
import struct
import subprocess
from tempfile import TemporaryDirectory
import time

import numpy as np
import psutil
from pyproj import Transformer
from shapely import Polygon, make_valid, union_all
from shapely.geometry import shape
from shapely.ops import transform


def read_json(path):
    return json.loads(path.read_bytes())


def compare(folder):
    with (folder / "Manhattan.glb").open("rb") as stream:
        stream.seek(12)
        doc = json.loads(stream.read(struct.unpack("<II", stream.read(8))[0]))
        stream.read(8)
        data = stream.read()

    def array(index, dtype):
        view = doc["bufferViews"][doc["accessors"][index]["bufferView"]]
        return np.frombuffer(data, dtype, view["byteLength"] // 4, view["byteOffset"])

    index = next(i for i, n in enumerate(doc["nodes"]) if n["name"] == "Roof")
    mesh = doc["meshes"][doc["nodes"][index]["mesh"]]["primitives"][0]
    points = array(mesh["attributes"]["POSITION"], "<f4").reshape(-1, 3)
    enu = points[:, [0, 2, 1]] * [1, -1, 1]
    frame = np.array(doc["extras"]["enu_to_ecef"]).reshape(4, 4).T
    xyz = enu @ frame[:3, :3].T + frame[:3, 3]
    longitude, latitude, height = Transformer.from_crs(4978, 4979, always_xy=True).transform(*xyz.T)
    to_m = Transformer.from_crs(4326, 32618, always_xy=True).transform
    east, north = to_m(longitude, latitude)
    offset = doc["extras"]["origin_lon_lat_height"][2]
    triangles = np.column_stack([east, north, height - offset])[
        array(mesh["indices"], "<u4").reshape(-1, 3)]
    buildings = doc["extras"]["buildings"]
    reference = read_json(folder / "nyc.json")
    keys = Counter(row.get("bin") for row in reference)
    truth = {r["bin"]: r for r in reference if r.get("bin") and keys[r["bin"]] == 1}
    counts = Counter(row["bin"] for row in buildings)
    errors, overlap, distance, roundtrip = [], [], [], []
    for item in buildings:
        start = item["roof_first_triangle"]
        roof = triangles[start:start + item["roof_triangles"]]
        assert len(roof) > 0
        h = np.median(roof[:, :, 2]) - item["base_m"]
        roundtrip.append(abs(h - item["height_m"]))
        key = item["bin"]
        if item["part"] or counts[key] != 1 or key not in truth or key.endswith("000000"):
            continue
        ref = truth[key]
        polygon = make_valid(transform(to_m, shape(ref["the_geom"])))
        model = union_all([Polygon(t[:, :2]) for t in roof])
        overlap.append(model.intersection(polygon).area / model.union(polygon).area)
        distance.append(model.centroid.distance(polygon.centroid))
        feet = float(ref.get("height_roof") or 0)
        if feet > 0:
            errors.append(abs(h - feet * 0.3048))
    return dict(solids=len(buildings), max_roundtrip_m=max(roundtrip),
                unique_footprints=len(overlap), median_iou=np.median(overlap),
                median_centroid_m=np.median(distance), height_pairs=len(errors),
                median_abs_m=np.median(errors), mean_abs_m=np.mean(errors),
                p90_abs_m=np.percentile(errors, 90), within_5m=np.mean(np.array(errors) <= 5))


def benchmark(folder, exe, runs):
    plan = read_json(folder / "plan.json")
    osm = read_json(folder / plan["osm"])
    edit = next(e for e in osm["elements"] if e["type"] == "way" and e["id"] == 463593207)
    edit["tags"]["height"] = "430.5"
    records = {k: [] for k in ("glb", "3dtiles", "edit")}
    with TemporaryDirectory(dir=folder) as temp:
        tmp = Path(temp)
        (tmp / "edit.json").write_text(json.dumps(osm, ensure_ascii=False, separators=(",", ":")), encoding="utf8")
        plan.update(osm="edit.json", dem=str((folder / plan["dem"]).resolve()))
        (tmp / "plan.json").write_text(json.dumps(plan), encoding="utf8")
        for i in range(runs):
            for key in records:
                source = (tmp if key == "edit" else folder) / "plan.json"
                target = tmp / (f"model{i}.glb" if key == "glb" else f"{key}{i}")
                cmd = [exe, "geo", source, target, "--json"]
                if key != "glb":
                    cmd.extend(["--format", "3dtiles"])
                if key == "edit":
                    cmd.extend(["--previous", folder / "cesium"])
                before = time.perf_counter()
                with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc:
                    monitor = psutil.Process(proc.pid)
                    peak = 0
                    while proc.poll() is None:
                        try:
                            mem = monitor.memory_info()
                            peak = max(peak, getattr(mem, "peak_wset", mem.rss))
                        except psutil.NoSuchProcess:
                            break
                        time.sleep(0.005)
                    result = json.loads(proc.communicate()[0])
                elapsed = time.perf_counter() - before
                if not result["ok"]:
                    raise RuntimeError(result["error"])
                report = result["result"]
                records[key].append(dict(wall_s=elapsed, peak_mib=peak / 2**20,
                                         **{k: report[k] for k in ("elapsed_s", "load_s", "build_write_s", "bytes", "reused", "built")}))
        # Byte-identical tiles with and without incremental reuse, including hierarchy.
        clean = tmp / "fresh"
        subprocess.run([exe, "geo", tmp / "plan.json", clean, "--format", "3dtiles"],
                       check=True, stdout=subprocess.DEVNULL)
        for path in clean.iterdir():
            assert path.read_bytes() == (tmp / "edit0" / path.name).read_bytes()
    summary = {key: {k: statistics.median(row[k] for row in rows)
                     for k in rows[0]} for key, rows in records.items()}
    return dict(medians=summary, incremental_identical=True, samples=records)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    report = {"comparison": compare(args.folder), **benchmark(args.folder, args.exe, args.runs)}
    (args.folder / "benchmark.json").write_text(json.dumps(report, indent=2), encoding="utf8")
    print(json.dumps({k: v for k, v in report.items() if k != "samples"}, indent=2))
