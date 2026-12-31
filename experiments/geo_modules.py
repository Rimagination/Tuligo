"""Extract compact instancing inputs from the existing Midtown AI tiles.
The source glTF is Y-up. Runtime wall frames are in district east/north/up metres.
"""
import argparse
import json
from pathlib import Path
import struct
import time

import numpy as np


def extract(path):
    data = path.read_bytes()
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:end])

    def read(index, dimensions):
        a = doc["accessors"][index]
        v = doc["bufferViews"][a["bufferView"]]
        if a["componentType"] != 5126 or v.get("byteStride", dimensions*4) != dimensions*4:
            raise ValueError(f"Expected packed float attributes in {path}")
        start = end+8+v.get("byteOffset", 0)+a.get("byteOffset", 0)
        return np.frombuffer(data, "<f4", a["count"]*dimensions, start).reshape(-1,4,dimensions)

    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            attrs = prim["attributes"]
            if "COLOR_0" not in attrs:
                continue
            q = read(attrs["POSITION"], 3)[:, :, [0,2,1]] * [1,-1,1]
            uv = read(attrs["TEXCOORD_0"], 2)
            tint = read(attrs["COLOR_0"], 3)
            ids = np.floor((uv[:, :, 0]+.25)/64)
            if np.any((ids < 1) | (ids > 12) | (ids != ids[:, :1])):
                raise ValueError(f"Use the tagged kit tiles from geo_kit.py, got {path}")
            style = ids[:, 0]
            edge = q[:, 1, :2] - q[:, 0, :2]
            width = np.linalg.norm(edge, axis=1)
            height = q[:, 3, 2] - q[:, 0, 2]
            # Geodetic up diverges slightly from district up at the edges.
            lean = q[:, 3, :2] - q[:, 0, :2]
            if np.any(width < .01) or np.any(height < .01) or np.max(np.abs(lean)) > .08:
                raise ValueError(f"Invalid wall frame in {path}")
            q[:, 0, :2] += .5*lean
            # Upper walls use grid units counted from top left. For shopfronts,
            # keep the precise span of the entrance in atlas coordinates.
            grid = (uv[:, 1] - uv[:, 3])*8
            base = uv[:, 3].copy()
            base[:, 0] -= 64*style
            grid[style >= 9, 0] /= 8
            grid[style >= 9, 1] = 1
            if np.any(grid <= 0):
                raise ValueError(f"Nonpositive facade grid in {path}")
            yield np.column_stack([q[:, 0], width, edge/width[:,None], height, style,
                                   base*8, grid, tint[:, 3], tint[:, 0, 0]/tint[:, 3, 0]]).astype("<f4")


def build(root):
    start = time.perf_counter()
    src = root / "kit"
    leaves = sorted(src.glob("2-*.glb"))
    if not leaves:
        raise FileNotFoundError("Run experiments/geo_kit.py first")
    walls = np.concatenate([batch for path in leaves for batch in extract(path)])
    if walls.shape[1] != 16 or not np.isfinite(walls).all():
        raise ValueError("Bad module data")
    # Group by midpoint in ~80 m cells to skip distant blocks cheaply.
    mid = walls[:, :2]+walls[:, 4:6]*walls[:, 3:4]*.5
    cells = np.floor(mid/80).astype(int)
    walls = walls[np.lexsort((cells[:, 1], cells[:, 0]))]
    dest = root / "modules.bin"
    dest.write_bytes(struct.pack("<4sIII", b"MOD1", len(walls), 16, 80) + walls.tobytes())
    elapsed = time.perf_counter()-start
    counts = {}
    for name, ids in {"stone":[1,2,5], "brick":[3,4], "glass":[6,7,8], "street":[9,10,11,12]}.items():
        group = walls[np.isin(walls[:,7], ids)]
        counts[name] = {"walls":len(group)}
        if name != "street":
            counts[name]["bays"] = int(np.prod(group[:,10:12], axis=1).sum())
    stats = dict(seconds=elapsed, tiles=len(leaves), walls=len(walls), groups=counts,
                 kit_bytes=sum(p.stat().st_size for p in src.iterdir() if p.is_file()),
                 layout_bytes=dest.stat().st_size)
    (root/"modules-build.json").write_text(json.dumps(stats,indent=2),encoding="utf8")
    return stats


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, nargs="?", default=Path("outputs/geo-midtown"))
    print(json.dumps(build(parser.parse_args().root),indent=2))
