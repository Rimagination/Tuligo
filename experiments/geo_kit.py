"""Prepare an optional, shader-driven set of AI facades on Tuligo's Midtown tiles.
The integer part of U carries an atlas ID. REPEAT samplers ignore the offset,
so viewers without city_look.js still display the procedural fallback.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import shutil
import struct
import time

import numpy as np


PACK = Path(__file__).with_name("midtown_kit")
SHEETS = ("masonry.jpg", "towers.jpg", "lobby.jpg")
# Options within a material share the same building seed on every elevation.
STYLES = {
    "Limestone piers": (1,),
    "Sandstone trim": (2,),
    "Brick sash": (3, 4),
    "Precast grid": (5, 6),
    "Curtain wall": (7,),
    "Metal fins": (8,),
    "Street glazing": (9, 10, 11, 12),
}
STRIDE = 64
ENTRANCES = {1:(9,10), 2:(9,10), 3:(12,10), 4:(12,9),
             5:(11,10), 6:(10,11), 7:(11,10), 8:(10,11)}


def tag(path, target, stats):
    data = bytearray(path.read_bytes())
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:end])
    if doc["extras"]["facade"] != "midtown-v2":
        raise ValueError(f"Expected midtown-v2 in {path}")
    stats["solids"] += len(doc["extras"]["buildings"])

    def stream(index, n):
        accessor = doc["accessors"][index]
        view = doc["bufferViews"][accessor["bufferView"]]
        if accessor["componentType"] != 5126 or view.get("byteStride", n*4) != n*4:
            raise ValueError(f"Expected packed float attributes in {path}")
        offset = end + 8 + view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        return np.frombuffer(data, "<f4", accessor["count"]*n, offset).reshape(-1, 4, n)

    # The native writer emits upper facades before the Street glazing batch.
    # Match the shared edge so each lobby uses the style of its own wall.
    above = {}
    for mesh in doc["meshes"]:
        for primitive in mesh["primitives"]:
            mat = doc["materials"][primitive["material"]]
            name = mat["name"]
            if name not in STYLES:
                continue
            attrs = primitive["attributes"]
            uv = stream(attrs["TEXCOORD_0"], 2)
            if uv.min() < 0 or uv[:, :, 0].max() >= STRIDE - 1:
                raise ValueError(f"UV outside the untagged range in {path}")
            # Existing UVs count 8 bays by 8 floors per procedural repeat.
            seed = (uv[:, 3, 0]*8 + uv[:, 3, 1]*24).round().astype(int)
            idx = np.take(STYLES[name], seed, mode="wrap")
            pos = stream(attrs["POSITION"], 3)
            if name == "Street glazing":
                idx = np.array([ENTRANCES[above[wall[3:1:-1].tobytes()]][int(s//4)%2]
                                for wall, s in zip(pos, seed)])
                # Center one entrance. Repeat the flanking display bays only.
                width = np.linalg.norm(pos[:, 1] - pos[:, 0], axis=1)
                height = np.linalg.norm(pos[:, 3] - pos[:, 0], axis=1)
                units = np.rint((width/(height*3.75)-1.)/.72).clip(0,40)
                span = np.select([width < 5.8, width < 9.6], [.24, .62], default=1.+.72*units)
                uv[:, :, 0] = 16.5 + span[:, None]*np.array([-.5, .5, .5, -.5])
                uv[:, :, 1] = [1, 1, 0, 0]
            else:
                above.update((wall[:2].tobytes(), style) for wall, style in zip(pos, idx))
            uv[:, :, 0] += STRIDE * idx[:, None]
            stats["panels"].update(map(int, idx))
    target.write_bytes(data)


def prepare(src, dst):
    start = time.perf_counter()
    if src.resolve() == dst.resolve() or not (src / "tileset.json").is_file():
        raise ValueError("Choose a separate output folder and an existing Midtown tileset.")
    dst.mkdir(exist_ok=True)
    stats = {"solids": 0, "panels": Counter(), "leaf_tiles": 0}
    for path in sorted(src.iterdir()):
        if path.match("2-*.glb"):
            tag(path, dst / path.name, stats)
            stats["leaf_tiles"] += 1
        elif path.suffix in (".glb", ".png", ".jpg"):
            shutil.copyfile(path, dst / path.name)
    if not stats["panels"]:
        raise ValueError("No Midtown facade primitives found")
    for sheet in SHEETS:
        shutil.copyfile(PACK / sheet, dst / sheet)
    tileset = json.loads((src / "tileset.json").read_bytes())
    tileset["extras"]["facade_kit"] = {
        "shader": "city_look.js / midtown_kit.js",
        "images": SHEETS, "origin": "AI-generated, illustrative only",
        "fallback": "procedural", "u_stride": STRIDE,
    }
    (dst / "tileset.json").write_text(json.dumps(tileset, ensure_ascii=False, indent=2), encoding="utf8")
    stats["elapsed_s"] = time.perf_counter() - start
    stats["quads"] = sum(stats["panels"].values())
    stats["atlas_bytes"] = sum((dst / name).stat().st_size for name in SHEETS)
    for name, folder in (("base", src), ("kit", dst)):
        stats[name + "_bytes"] = sum(p.stat().st_size for p in folder.iterdir() if p.is_file())
    return stats


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, nargs="?", default=Path("outputs/geo-midtown"))
    root = parser.parse_args().root
    result = prepare(root / "roads", root / "kit")
    print(json.dumps(result, indent=2))
    (root / "kit-build.json").write_text(json.dumps(result, indent=2), encoding="utf8")
