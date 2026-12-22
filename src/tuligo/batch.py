"""Local multi-view rendering. Fresh projects, immutable requests and small receipts."""
from contextlib import contextmanager, nullcontext, redirect_stderr, redirect_stdout
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import time

from .engine import camera, delivery, proof
from .engine.studio import digest, signature


# Distant fill and two coloured sources. This is an appearance study, not photometry.
NIGHT = dict(fill=.085, sky=.065, exposure=.83, bloom=.09, haze=.0001, grain=0.,
             softboxes=[
                 dict(azimuth_deg=-48., elevation_deg=38., size_deg=[46., 42.], radiance=[1., 1.65, 3.2]),
                 dict(azimuth_deg=-125., elevation_deg=15., size_deg=[40., 26.], radiance=[6., 3.2, 1.3])])


def _art(request, job):
    return {**request["art"], **(NIGHT if job.get("lighting") == "night" else {})}


def _keys(data, allowed):
    if not isinstance(data, dict):
        raise ValueError("Expected a JSON object")
    extra = set(data).difference(allowed.split())
    if extra:
        raise ValueError("Unknown settings: " + ", ".join(sorted(extra)))


def _inputs(plan, only, width, spp):
    plan = Path(plan).resolve(strict=True)
    return resolve_request(camera.read(plan), plan.parent, only, width, spp)


def resolve_request(cfg, base, only, width, spp, *, allow_empty=False):
    """Resolve cameras and external inputs once, before emitting design variants."""
    _keys(cfg, "scene sha256 art context sun preset no_floor width spp views")
    scene = (base / cfg["scene"]).resolve(strict=True)
    sha = digest(scene)
    if cfg.get("sha256", sha) != sha:
        raise ValueError("Model hash differs from the locked plan")
    preset = cfg.get("preset", "daylight")
    if preset not in camera.PRESETS or type(cfg.get("no_floor", False)) is not bool:
        raise ValueError("Use studio, daylight or dusk and a boolean no_floor")
    def load(value):
        return camera.read(base / value) if isinstance(value, str) else value

    art = load(cfg.get("art", {}))
    if not isinstance(art, dict):
        raise ValueError("art must be an object or JSON file")
    sun = cfg.get("sun")
    if sun is not None and not (
        isinstance(sun, list) and len(sun) == 2 and
        all(type(v) in (float, int) and math.isfinite(v) for v in sun)
        and -90 <= sun[1] <= 90
    ):
        raise ValueError("Use sun: [azimuth, elevation] in degrees")
    assets = {}
    if "context" in cfg:
        context = (base / cfg["context"]).resolve(strict=True)
        assets["context.json"] = context
        for mesh in camera.read(context).get("meshes", []):
            name = mesh["file"]
            if (not isinstance(name, str) or Path(name).name != name or
                    any(c in name for c in "/\\:") or not name.endswith(".bin")):
                raise ValueError("Context meshes must be local .bin filenames")
            src = (context.parent / name).resolve(strict=True)
            if src.parent != context.parent:
                raise ValueError("Mesh escapes the context folder")
            assets[name] = src
    views = cfg["views"]
    if not isinstance(views, dict) or (not views and not allow_empty):
        raise ValueError("Expected a nonempty views object")
    names = list(views) if only is None else list(only)
    if (not names and not allow_empty) or len(set(n.casefold() for n in names)) != len(names):
        raise ValueError("Select unique camera names")
    jobs = {}
    for name in names:
        delivery.label_name(name)
        if name not in views:
            raise ValueError("Unknown camera: " + name)
        spec = views[name]
        if isinstance(spec, str):
            spec = {"shot": spec}
        _keys(spec, "shot width spp lighting")
        shot = load(spec["shot"])
        if not isinstance(shot, dict) or not shot:
            raise ValueError("Expected a camera for " + name)
        _keys(shot, "eye_m target_m sensor_mm lens_mm azimuth_deg elevation_deg sun_from_right height_ratio")
        view = camera.camera(None, shot=shot)
        if sun is not None:
            view.update(azimuth_deg=sun[0], elevation_deg=sun[1])
        w = width if width is not None else spec.get("width", cfg.get("width", 1280))
        n = spp if spp is not None else spec.get("spp", cfg.get("spp", 32))
        if not (type(w) is type(n) is int and 64 <= w <= 8192 and
                32 <= round(w * view["height_ratio"]) <= 8192 and 1 <= n <= 4096):
            raise ValueError("Invalid resolution or sample count for " + name)
        if art.get("output_width", w) != w:
            raise ValueError("Set output width in the plan, not in art")
        jobs[name] = dict(shot=view, width=w, spp=n)
        if "lighting" in spec:
            if spec["lighting"] != "night":
                raise ValueError("Use lighting: night, or omit for project lighting")
            jobs[name]["lighting"] = "night"
    request = dict(schema=1, scene_sha256=sha, preset=preset, art=art,
                   no_floor=bool(assets) or cfg.get("no_floor", False),
                   context={k: digest(v) for k, v in assets.items()}, views=jobs)
    # Reject non-finite JSON before creating any output.
    json.dumps(request, allow_nan=False)
    return scene, assets, request


def _render(project, scene, assets, request, job, runtime):
    started = time.perf_counter()
    meta = camera.trace(scene, project, prepare=True, preset=request["preset"],
                        art=_art(request, job), no_floor=request["no_floor"],
                        shot=job["shot"], width=job["width"], spp=job["spp"])
    if meta["scene_sha256"] != request["scene_sha256"]:
        raise ValueError("Model changed during batch")
    if assets:
        for name, src in assets.items():
            shutil.copyfile(src, project / name)
            if digest(project / name) != request["context"][name]:
                raise ValueError("Context changed during batch: " + name)
        shot = dict(job["shot"], context="context.json")
        (project / "shot.json").write_text(json.dumps(shot, allow_nan=False), encoding="utf8")
    args = proof.options([str(project), "--series", "frame", "--rounds", "1",
                          "--record-proof", "--width", str(job["width"]), "--spp", str(job["spp"])])
    with (project / "render.log").open("x", encoding="utf8") as log:
        with redirect_stdout(log), redirect_stderr(log):
            proof.execute(args, runtime=runtime)
    return dict(seconds=round(time.perf_counter() - started, 3), warnings=meta["warnings"])


def _verified(project, request, job):
    receipt = delivery.verified(project, "frame")
    folder = project / "rounds"
    summary = camera.read(folder / "frame-summary.json")
    info = camera.read(folder / "frame1.json")
    shot = camera.read(project / "shot.json")
    if (summary["lock"]["Plant.glb"] != request["scene_sha256"] or
            any(shot.get(k) != v for k, v in job["shot"].items()) or
            any(summary["lock"].get(k) != v for k, v in request["context"].items()) or
            camera.read(project / "art.json") != {**camera.PRESETS[request["preset"]], **_art(request, job)} or
            info["height"] != math.floor(job["width"]*job["shot"]["height_ratio"] + .5) or
            any(info[k] != job[k] for k in ("width", "spp")) or
            not {"frame1.png", "frame1-view.jpg", "frame1.json", "frame-summary.json"} <= receipt["files"].keys()):
        raise ValueError("Output differs from the locked batch: " + str(project))
    return dict(image=str(folder / "frame1.png"), preview=str(folder / "frame1-view.jpg"),
                render_s=summary["history"][0]["render_s"], width=info["width"],
                height=info["height"], spp=info["spp"],
                engineering_review=summary.get("engineering_review", []))


def _native_failure(project):
    logs = sorted((project / "cache").glob("failed-frame*.log"))
    if not logs:
        return None
    with logs[-1].open("rb") as stream:
        stream.seek(max(0, logs[-1].stat().st_size - 2048))
        tail = stream.read().decode("utf8", errors="replace").splitlines()
    reason = next((s for s in reversed(tail) if s.strip() and not s.startswith("note:")), "render failed")
    return reason[:200] + " (" + str(logs[-1].relative_to(project.parents[1])) + ")"


@contextmanager
def _writer(root):
    """Release automatically on process exit, including an interrupted GPU run."""
    with (root / ".writer").open("a+b") as stream:
        stream.seek(0)
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            raise RuntimeError("Cannot lock batch. Check --status before resuming.") from error
        yield


def _view_key(request, job):
    """A frame depends on its resolved camera, not its label or sibling cameras."""
    return signature(dict(scene=request["scene_sha256"], context=request["context"],
                          no_floor=request["no_floor"], camera=job,
                          art={**camera.PRESETS[request["preset"]], **_art(request, job)}))


def _sources(root):
    path = root / "sources.json"
    return camera.read(path) if path.is_file() else {}


def _previous(previous, request):
    """Read a previous run without writing to it. Link directly to the actual take."""
    old = Path(previous).resolve(strict=True)
    previous_request = camera.read(old / "request.json")
    links = _sources(old)
    available = {}
    for name, job in previous_request["views"].items():
        delivery.label_name(name)
        takes = sorted((old / ("view-" + name)).glob("take-*"))
        project = takes[-1] if takes else Path(links[name]) if name in links else None
        if project and delivery.receipt(project, "frame").is_file():
            available[_view_key(previous_request, job)] = project
    found, verified, stale = {}, {}, []
    for name, job in request["views"].items():
        project = available.get(_view_key(request, job))
        if not project:
            continue
        try:
            verified[name] = _verified(project, request, job)
        except (OSError, ValueError, KeyError, TypeError, RuntimeError):
            stale.append(name)
        else:
            found[name] = str(project.resolve(strict=True))
    return found, verified, stale


def run(plan, folder=None, *, only=None, width=None, spp=None, check=False, resume=False, status=False,
        previous=None, _runtime=None):
    if sum((check, resume, status)) > 1:
        raise ValueError("Select one mode")
    scene, assets, request = _inputs(plan, only, width, spp)
    jobs = request["views"]
    result = dict(views=len(jobs), scene_sha256=request["scene_sha256"],
                  visual_review_required=True, delivery_allowed=False, reconstruction_verified=False)
    if previous is not None and (resume or status):
        raise ValueError("Use --previous only when starting or planning a new batch")
    sources, verified = {}, {}
    if previous is not None:
        sources, verified, stale = _previous(previous, request)
        todo = [key for key in jobs if key not in sources]
        result.update(reusable=len(sources), to_render=len(todo), next_views=todo[:8],
                      stale=len(stale), stale_examples=stale[:3])
    if check:
        from .engine.diagnostics import inventory
        return dict(result, mode="check", inventory=inventory(scene), pbr_slots=len(request["art"].get("pbr", {})),
                    mesh_files=len(assets) - int(bool(assets)), renders=0)
    if not folder:
        raise ValueError("Supply a batch folder, or use --check")
    root = Path(folder).resolve()
    lock = root / "request.json"
    if resume or status:
        if signature(camera.read(lock)) != signature(request):
            raise ValueError("Batch inputs or options changed. Use a new folder.")
    else:
        root.mkdir(parents=True)
        if sources:
            delivery.write(root / "sources.json", sources)
        delivery.write(lock, request)
    with nullcontext() if status else _writer(root):
        return _execute(root, scene, assets, request, result, status, _runtime, verified)


def _execute(root, scene, assets, request, result, status, runtime, verified):
    jobs = request["views"]
    sources = _sources(root)
    runtime = runtime or proof.Runtime(offline=True)
    complete, pending, failed, warnings = {}, [], {}, set()
    reused = 0
    stopped = False
    for name, job in jobs.items():
        # Unfinished projects are preserved. A retry always gets a fresh folder.
        work = root / ("view-" + name)
        if work.resolve().parent != root:
            raise ValueError("Invalid output folder")
        try:
            rendered_now = False
            attempts = sorted(work.glob("take-*"))
            project = attempts[-1] if attempts else None
            if project and project.resolve().parent != work:
                raise ValueError("Invalid take folder")
            if project is None and name in sources:
                project = Path(sources[name])
                if not delivery.receipt(project, "frame").is_file():
                    raise ValueError("Missing inherited frame. Start a new batch without this reference.")
            if project and delivery.receipt(project, "frame").is_file():
                frame = verified.get(name) or _verified(project, request, job)
                reused += 1
                tag = project / "timing.json"
                details = camera.read(tag) if tag.is_file() else {}
            elif status or stopped:
                if project:
                    reason = _native_failure(project)
                    if reason:
                        failed[name] = reason
                        continue
                pending.append(name)
                continue
            else:
                project = work / f"take-{len(attempts)+1:06d}"
                details = _render(project, scene, assets, request, job, runtime)
                delivery.write(project / "timing.json", details)
                frame = _verified(project, request, job)
                rendered_now = True
            warnings.update(details.get("warnings", []))
            if frame["engineering_review"]:
                warnings.add("Review engineering findings in the per-view summaries.")
            complete[name] = {**details, **frame, "inherited": name in sources,
                              "rendered_now": rendered_now}
        except (OSError, ValueError, TypeError, KeyError, RuntimeError, ArithmeticError, subprocess.SubprocessError) as exc:
            failed[name] = str(exc)[:360]
            # Do not launch the same failing native runtime for every remaining view.
            if isinstance(exc, subprocess.SubprocessError):
                failed[name] = _native_failure(project) or failed[name]
                stopped = True
    result.update(verified=len(complete), reused=reused, rendered=len(complete) - reused,
                  missing=len(pending), failures=len(failed), review_required=bool(failed or pending or
                  any(v["engineering_review"] for v in complete.values())),
                  warnings=sorted(warnings)[:4], folder=str(root))
    if failed:
        result["first_failure"] = next(iter(failed.items()))
    if pending:
        result["next_missing"] = pending[:4]
    if not status:
        # Number each run so previous failures and timings are never replaced.
        path = root / f"report-{len(list(root.glob('report-*.json')))+1:06d}.json"
        result["report"] = str(path)
        delivery.write(path, dict(result, frames=complete, errors=failed, pending=pending))
    return result
