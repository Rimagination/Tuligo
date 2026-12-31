"""Repeat six native editing checks. Run from the repository root with --help."""
import argparse
import copy
import filecmp
import hashlib
import json
import os
import shutil
import statistics
import struct
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path
from time import perf_counter

ROOT = Path(__file__).resolve().parents[1]
EX = ROOT / "examples"
WALK = ROOT / "src/tuligo/engine/runtime/src/native/walk.json"
# One changed parameter per trial, with dependent nodes retained.
CASES = {
    "lamp": ("raise", "height_m"),
    "planter": ("wall", "distance_m"),
    "sofa": ("lift", "delta_m"),
    "pastry": ("blend", "weight"),
    "actor": ("fit", "factor"),
    "BoxTextured": ("neck", "height_m"),
}


def read(path):
    return json.loads(path.read_bytes())


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf8")
    return path


def run(*args):
    p = subprocess.run([EXE, *map(str, args)], capture_output=True)
    if p.returncode:
        raise RuntimeError((args, p.stderr[-700:], p.stdout[-700:]))
    # Skinning can print progress lines before the CLI JSON.
    return json.loads(p.stdout.splitlines()[-1])["result"] if "--json" in args else None


@contextmanager
def host(*args):
    with subprocess.Popen([EXE, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as p:
        def send(**msg):
            p.stdin.write((json.dumps(msg) + "\n").encode())
            p.stdin.flush()
            return json.loads(p.stdout.readline())

        try:
            yield send
        finally:
            p.stdin.close()
            p.wait(timeout=10)
            if p.returncode:
                raise RuntimeError(f"session exited {p.returncode}")


def checked(send, cmd, **params):
    msg = send(cmd=cmd, **params)
    if not msg["ok"]:
        raise RuntimeError((cmd, msg))
    return msg["result"]


def mcp(send, cmd, model=None, fail=False, **params):
    args = {"command": dict(cmd=cmd, **params)}
    if model is not None:
        args["model"] = model
    r = send(jsonrpc="2.0", id=2, method="tools/call",
             params={"name": "tuligo_edit", "arguments": args})["result"]
    assert r["isError"] == fail, r
    return r.get("structuredContent")


def shared(source, nodes):
    with host("mcp") as send:
        send(jsonrpc="2.0", id=1, method="initialize", params={})
        parts = mcp(send, "open", model=read(EX / "lamp/model.json"))
        assert len(parts["primitives"]) == 3
        assert mcp(send, "apply", nodes=nodes)["revision"] == 1
    with host("session", source) as send:
        send(jsonrpc="2.0", id=1, method="initialize", params={})
        r = mcp(send, "apply", nodes=nodes)
        assert checked(send, "state")["nodes"] == len(nodes)
        checked(send, "undo")
        mcp(send, "set", id="raise", params={"height_m": .01},
            if_revision=r["revision"], fail=True)
        mcp(send, "export", path="forbidden.glb", fail=True)
        state = mcp(send, "state")
        assert state["nodes"] == 0 and state["redo"] == 1
        bad = dict(id="bad", primitive=0, op="move", delta_m=[0, 0, 1],
                   select={"faces": [99999999]})
        assert not send(cmd="apply", nodes=[nodes[0], bad])["ok"]
        assert mcp(send, "state") == state
        assert checked(send, "redo")["nodes"] == len(nodes)


def prepare(name, work, box):
    src = work / (name + ".glb")
    if name == "BoxTextured":
        return box
    if name in ("sofa", "planter", "pastry"):
        recipe = read(ROOT / "experiments/procedural-pastry.json" if name == "pastry"
                      else EX / name / "recipe.json")
        recipe.pop("edits", None)
        dest = work / "forge"
        dest.mkdir()
        run("--forge", write(work / "recipe.json", recipe), dest)
        return dest / "model-0000.glb"
    model = EX / "lamp/model.json" if name == "lamp" else write(work / "model.json", read(WALK)["model"])
    run("model", model, src, "--json")
    return src


def textures(path):
    # Compare encoded pixels, including images in an externally authored GLB.
    data = path.read_bytes()
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    g = json.loads(data[20:end])
    result = []
    for img in g.get("images", []):
        view = g["bufferViews"][img["bufferView"]]
        start = end + 8 + view.get("byteOffset", 0)
        result.append(hashlib.sha256(data[start:start + view["byteLength"]]).hexdigest())
    return result


def benchmark(send, src, name, plan, work):
    which, key = CASES[name]
    runs = []
    for i, scale in enumerate((.96, 1.03, .98, 1.02, 1.)):
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            root = Path(tmp)
            variant = copy.deepcopy(plan)
            op = next(op for op in variant["nodes"] if op["id"] == which)
            param = op[key]
            op[key] = [v * scale for v in param] if isinstance(param, list) else param * scale
            file = write(root / "variant.json", variant)
            cold, hot = root / "cold.glb", root / "hot.glb"
            times = {}
            for mode in (["cold", "hot"] if i % 2 == 0 else ["hot", "cold"]):
                start = perf_counter()
                if mode == "cold":
                    run("edit", src, file, cold, "--json")
                else:
                    r = checked(send, "set", id=which, params={key: op[key]})
                    times["set_ms"] = (perf_counter() - start) * 1000
                    checked(send, "export", path=str(hot))
                times[mode + "_ms"] = (perf_counter() - start) * 1000
            assert filecmp.cmp(hot, cold, shallow=False), name
            assert len(r["changed_primitives"]) == 1
            runs.append({k: round(t, 4) for k, t in times.items()})
    med = {k: statistics.median(t[k] for t in runs) for k in runs[0]}
    return dict(median=med, trials=runs, changed=which, rebuilt=r["rebuilt"],
                cache_hits=r["cache_hits"], speedup=round(med["cold_ms"] / med["hot_ms"], 2))


def render(name, src, dest, work, tag, metrics):
    shot = dict(eye_m=[.112, -.17, .167], target_m=[0, 0, .016], sensor_mm=36, lens_mm=59)
    art = dict(glb_materials=True, exposure=.65, fill=.37,
               studio_set=dict(floor_rgb=[.46, .38, .30], roughness=.86))
    if name in ("lamp", "planter", "sofa"):
        art, shot = (read(EX / name / (k + ".json")) for k in ("art", "shot"))
        if name == "lamp":
            shot.update(lens_mm=70, target_m=[0, 0, .163])
        if name == "planter":
            shot.update(lens_mm=69)
    elif name == "pastry":
        art.update(ray_scale=40)
    elif name == "BoxTextured":
        shot.update(eye_m=[2.3, -3.1, 2.3], target_m=[0, 0, .13], lens_mm=61)
        art.update(fill=.7)
    elif name == "actor":
        job = read(WALK)
        del job["model"]
        job["glb"] = str(src.resolve())
        rig = work / ("rig-" + tag)
        result = run("rig", write(work / "rig.json", job), rig, "--frame", 10, "--json")
        # No project-specific dimensional rules are attached to the walk example.
        assert result["geometry_passed"] is not False and not result["review_required"]
        assert result["sole_check"]["passed"] and result["gait"]["contact_checked"]
        assert result["gait"]["max_leg_length_error_m"] < 1e-6
        metrics["rig_" + tag] = dict(bones=len(result["bones"]), frames=result["frames"],
                                     vertices=result["vertices"], bound=result["bound_nodes"],
                                     leg_error_m=result["gait"]["max_leg_length_error_m"],
                                     soles=result["sole_check"])
        src = rig / "Pose.glb"
        shot, art = job["video"]["keyframes"][0]["shot"], job["art"]
        shot.update(lens_mm=52, sensor_mm=36)
    shot["height_ratio"] = 512 / 640
    out = work / tag
    run("trace", src, out, "--shot", write(work / "shot.json", shot),
        "--art", write(work / "art.json", art), "--stream-glb",
        "--width", 640, "--height", 512, "--spp", 96, "--json")
    shutil.copyfile(out / "frames/000000.png", dest / f"{name}-{tag}.png")


def case(name, work, dest, box, trace):
    src = prepare(name, work, box)
    plan = read(EX / "edit" / (name + ".json"))
    nodes = plan["nodes"]
    if name == "lamp":
        shared(src, nodes)
    edited = work / "edited.glb"
    saved = dest / (name + ".json")
    with host("session", src) as send:
        before = checked(send, "state")
        checked(send, "apply", nodes=nodes)
        metrics = benchmark(send, src, name, plan, work)
        after = checked(send, "state")
        checked(send, "save", path=str(saved))
        checked(send, "export", path=str(edited))
    replay = work / "replay.glb"
    run("edit", src, saved, replay, "--json")
    assert filecmp.cmp(replay, edited, shallow=False)
    images = textures(src)
    assert textures(edited) == images
    with host("session", edited) as send:
        audit = {}
        for part in dict.fromkeys(n["primitive"] for n in nodes):
            a = checked(send, "query", primitive=part, audit=True)["topology"]
            assert a["boundary"] == 0 and a["inconsistent_or_nonmanifold"] == 0, (name, part, a)
            audit[str(part)] = a
        if name == "lamp":
            miss = send(cmd="query", primitive="Collar", select={"ray": [[0, 0, .5], [0, 0, -1]]})
            assert not miss["ok"] and "Ray missed" in miss["error"]
    metrics.update(before=before["triangles"], after=after["triangles"],
                   primitives=before["primitives"], images=len(images), audit=audit,
                   source_sha256=read(saved)["source_sha256"])
    if trace:
        for tag, glb in (("before", src), ("after", edited)):
            render(name, glb, dest, work, tag, metrics)
    if name in ("lamp", "BoxTextured"):
        shutil.copyfile(src, dest / (name + ".glb"))
        shutil.copyfile(edited, dest / (name + "-edited.glb"))
    return metrics


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "dist/native/tuligo-native.exe")
    parser.add_argument("--box", type=Path, required=True, help="Khronos BoxTextured.glb")
    parser.add_argument("--out", type=Path, required=True, help="A new directory")
    parser.add_argument("--trace", action="store_true", help="Vulkan comparison images and character rebind")
    parser.add_argument("--cases", nargs="+", choices=CASES, default=list(CASES))
    args = parser.parse_args()
    EXE = args.exe.resolve()
    os.environ["RAYON_NUM_THREADS"] = "6"
    args.out.mkdir(parents=True)
    results = {}
    for name in args.cases:
        with tempfile.TemporaryDirectory() as tmp:
            results[name] = case(name, Path(tmp), args.out, args.box.resolve(), args.trace)
            print(name, results[name]["median"], results[name]["speedup"], flush=True)
            write(args.out / "results.json", results)
    if args.trace:
        page = Path(__file__).with_suffix(".html").read_text(encoding="utf8")
        (args.out / "index.html").write_text(
            page.replace("__RESULTS__", json.dumps(results)), encoding="utf8")
