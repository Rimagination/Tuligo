"""In-process local jobs. Paths, detailed metrics and audit reports stay on disk."""
from importlib.util import find_spec
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parent


def intent(request=None, **options):
    from .engine.intent import resolve
    return resolve(request, **options)


def direct(**options):
    from .engine.direction import direct as run
    return run(**options)


def pipeline(plan=None, folder=None, **options):
    from .engine.pipeline import pipeline as run
    return run(plan,folder,**options)


def produce(plan=None, folder=None, **options):
    from .engine.production import produce as run
    return run(plan,folder,**options)


def forge(recipe, folder, *, verify=False, gpu_mesh=False):
    from .engine.forge import forge as build
    return build(recipe, folder, verify=verify, gpu_mesh=gpu_mesh)


def organic(plan, folder, *, rounds=3, render=False, spp=64, character=False):
    from .engine.organic_fit import run
    return run(plan, folder, rounds=rounds, render=render, spp=spp, character=character)


def softbody(plan, folder):
    from .engine.softbody import run
    return run(plan, folder)


def model(recipe, output):
    from .modeling import model as build_model
    return build_model(recipe, output)


def scan(scene, **options):
    from .engine.scan import scan as analyze
    return analyze(scene, **options)


def trace(scene, folder, **options):
    feedback = options.pop('feedback', None)
    if feedback is not None:
        from .engine.improve import feedback as run
        from .engine.camera import read
        if options.pop('prepare',False) or options.pop('supersample',1)!=1:
            raise ValueError('Use render.supersample in the feedback profile. Feedback requires a real render.')
        options.pop('adaptive',None)
        options.setdefault('width',1920)
        options.setdefault('spp',512)
        return run(scene,folder,policy=read(feedback).get('render',{}),**options)
    from .engine.camera import trace as path_trace
    return path_trace(scene, folder, **options)


def landscape(image, folder, **options):
    """Read a redlined site and draw an editable landscape concept in image coordinates."""
    try:
        from .engine.landscape import run
    except ModuleNotFoundError as exc:
        if exc.name in ("cv2", "shapely"):
            raise RuntimeError("Install tuligo[landscape] for this command") from exc
        raise
    return run(image, folder, **options)


def compose(scene, folder, **options):
    """Compile one static architectural GLB into a reviewable render plan."""
    from .compose import compose as run
    return run(scene, folder, **options)


def batch(plan, folder=None, **options):
    """Run a local multi-camera render plan and return a bounded receipt."""
    from .batch import run
    return run(plan, folder, **options)


def design(plan, folder, **options):
    """Measure, edit and compare static architecture variants in locked views."""
    from .engine.design import run
    return run(plan, folder, **options)


def improve(plan, scene, folder, **options):
    from .engine.improve import improve as run
    return run(plan,scene,folder,**options)


def diagnose(scene, **options):
    from .engine.diagnose import diagnose as run
    return run(scene,**options)


def iterate(scene, plan, folder, **options):
    from .engine.iterate import iterate as run
    return run(scene, plan, folder, **options)


def reference(image, folder, **options):
    from .engine.reconstruction import reference as analyze
    return analyze(image, folder, **options)


def compare(scene, reference, folder, **options):
    from .engine.reconstruction import compare as evaluate
    return evaluate(scene, reference, folder, **options)


def critique(folder, notes, report):
    from .engine.reconstruction import critique as evaluate
    return evaluate(folder, notes, report)


def reconstruct(plan, folder=None, **options):
    from .engine.workflow import reconstruct as run
    return run(plan, folder, **options)


def deliver(folder, notes, *, intent, output=None, check=False, model=None, production=None, review=None):
    from .engine.release import deliver as run
    return run(folder, notes, intent=intent, output=output, check=check, model=model,
               production=production,review=review)


def accept(folder, notes, report, *, target=None):
    from .engine.workflow import accept as decide
    return decide(folder, notes, report, target=target)


def evidence(files, *, profile='auto'):
    from .engine.arch_evidence import extract
    return extract(files,profile=profile)


def check(folder, *, assist=False, limit=4):
    if Path(folder).is_file():
        from .engine.constraints import check_file
        return check_file(folder,assist=assist,limit=limit)
    from .engine.arch_preflight import check as validate
    return validate(folder)


def doctor():
    from .engine.revisions import device
    return {
        "sculta": bool(shutil.which("sculta")),
        "rust": all(shutil.which(x) for x in ("rustc", "cargo")),
        "gpu_identified": bool(device()),
        "library": (ROOT / "assets").is_dir(),
        "runtime": (ROOT / "engine/runtime/Cargo.toml").is_file(),
        "modules": {m: find_spec(m) is not None for m in ("numpy", "PIL", "ezdxf", "pymupdf", "bs4")},
    }


def inspect(scene, rules=None, report=None, *, limit=4, lock=None, sources=None):
    from .engine.diagnostics import inspect as measure
    return measure(scene,rules,report,limit=limit,lock=lock,sources=sources)


def validate(scene, **options):
    from .engine.quality import validate as audit
    return audit(scene, **options)


def preview(scene, output, **options):
    from .engine.preview import preview as render_png
    return render_png(scene, output, **options)


def report(path, *, rule=None, limit=4):
    from .engine.diagnostics import report as summarize
    return summarize(path,rule=rule,limit=limit)


def assets(tags, *, catalog=(), limit=5, verify=False):
    from .engine.shelf import Shelf
    if limit <= 0:
        raise ValueError("Expected a positive result limit")
    shelf = Shelf(*catalog)
    results = []
    for ident, use, height, license_id in shelf.query(tags, limit):
        if verify:
            shelf.load(ident)
        results.append(dict(id=ident, use=use, height_m=height, license=license_id))
    return results


def start(folder):
    from .engine import building
    path = Path(folder).resolve()
    building.start(path)
    return {"folder": str(path)}


def build(folder, *, revision="v1", mode="full", profile=None):
    from .engine import building
    return building.run(Path(folder).resolve(strict=True), revision, mode, profile)


def _summary(out, record):
    from .engine.visual_loop import acceptable
    return dict(folder=str(out), images=[k+".png" for k in record["images"]],
                checks=[v["checks"] for v in record["images"].values()],
                preview=record["preview"], within_bands=acceptable(record),
                report="render.json")


def photo(base, out, *, levels="4", full=False, profile=None):
    from .engine import appearance
    values = [int(x) for x in str(levels).split(",")]
    if len(values) == 1:
        values *= len(appearance.CATEGORIES)
    if len(values) != len(appearance.CATEGORIES) or any(not 0 <= x <= 4 for x in values):
        raise ValueError("Expected one or four levels in 0..4")
    state = dict(zip(appearance.CATEGORIES, values))
    base, out = Path(base).resolve(strict=True), Path(out).resolve()
    record = appearance.make(base, out, state, small=not full, profile=profile)
    return _summary(out, record)


def verify(base, out):
    """Recheck both final views against the reference inputs, without a GPU."""
    from .engine import appearance
    base, out = Path(base).resolve(strict=True), Path(out).resolve(strict=True)
    record = json.loads((out / "render.json").read_bytes())
    if record["preview"]:
        raise ValueError("verify requires a full photo delivery")
    appearance.check_variant(base, out, record["state"], appearance.locked(base), record)
    return _summary(out, record)


def render(argv):
    from .engine import proof
    args = proof.options(argv)
    labels = [args.series] + [f"{args.series}_{i+2}" for i in range(len(args.variants or []))]
    results = proof.execute(args)
    series = []
    for label, reused in zip(labels, results, strict=True):
        actual = reused or label
        file = args.project / "rounds" / (actual+"-summary.json")
        info = json.loads(file.read_bytes())
        item = dict(series=actual, reused=bool(reused), report=file.name)
        if info.get("rank_by_bands"):
            item["candidate"] = info["rank_by_bands"]+".png"
        if info.get("engineering_review"):
            item["review"] = info["engineering_review"]
        series.append(item)
    return {"folder": str(args.project / "rounds"), "results": series,
            "visual_review_required": True, "reconstruction_verified": False}


def guide(topic=None):
    files = {p.stem: p for p in (ROOT / "references").glob("*.md")}
    if topic is None:
        return {"topics": sorted(files)}
    if topic not in files:
        raise ValueError("Unknown guide. Run tuligo guide to list topics.")
    return {"topic": topic, "text": files[topic].read_text("utf-8-sig")}
