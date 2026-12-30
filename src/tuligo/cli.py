"""Tuligo console boundary. Only this layer handles argv, exit codes and output."""
import argparse
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
import runpy
import sys
import time

from . import __version__, api, brief
from .engine.diagnostics import DesignError
from .engine.examples import RULES, FRAME, example, describe

TOOLS = {
    "project": "studio", "audit": "cycle",
    "intake": "arch_intake", "cad": "cad_intake", "math": "audit_math",
    "layout": "layout_review", "controls": "controls", "bake": "bake",
    "materialcraft": "materialcraft", "register-materialcraft": "register_materialcraft",
    "review": "blind_review", "refine": "visual_loop", "trial": "mixed_trial",
}
JOBS = {"intent": api.intent, "produce": api.produce, "pipeline": api.pipeline,
        "direct": api.direct,
        "brief": brief.read,
        "batch": api.batch, "compose": api.compose, "design": api.design, "landscape": api.landscape,
        "diagnose": api.diagnose, "improve": api.improve,
        "iterate": api.iterate, "forge": api.forge,
        "organic": api.organic, "softbody": api.softbody, "model": api.model, "scan": api.scan, "trace": api.trace, "reference": api.reference,
        "compare": api.compare, "critique": api.critique,
        "reconstruct": api.reconstruct, "accept": api.accept, "deliver": api.deliver,
        "preview": api.preview, "validate": api.validate, "report": api.report, "evidence": api.evidence, "check": api.check, "inspect": api.inspect, "assets": api.assets, "doctor": api.doctor, "guide": api.guide, "start": api.start,
        "build": api.build, "photo": api.photo, "verify": api.verify}


def _render_acceleration(parser):
    parser.add_argument('--adaptive-min',metavar='SPP',type=int,help='adaptive minimum samples per pixel, relative error 0.035, preserve an explicit art policy')
    parser.add_argument('--sobol',action='store_true',help='use scrambled PBRT Sobol camera samples')
    parser.add_argument('--oidn-shared',metavar='TRUSTED_DLL',help='absolute path to a trusted OIDN 2.x DLL for Vulkan/CUDA denoising')


def reconstruction_commands(sub, *, reference_choices=True):
    # Reading a receipt or a guide must not initialise NumPy, BLAS and Pillow.
    origins = None
    if reference_choices:
        from .engine.reconstruction import ORIGINS
        origins = ORIGINS
    native = sub.add_parser("forge", help="Rust procedural geometry and Vulkan PBR textures (guide forge)")
    native.add_argument("recipe", help="native JSON recipe with optional revisions")
    native.add_argument("folder", help="new output directory")
    native.add_argument("--gpu-mesh", action="store_true", help="generate supported parametric meshes with Vulkan compute")
    native.add_argument("--verify", action="store_true", help="rebuild each revision in isolation and compare complete GLBs")
    design = sub.add_parser("design", help="Rust dimension edits, sightlines and locked views (guide design)")
    design.add_argument("plan", help="JSON study, paths relative to plan")
    design.add_argument("folder", help="new output folder")
    design.add_argument("--render", action="store_true", help="render every variant with the same cameras")
    design.add_argument("--width", type=int, help="override camera widths")
    design.add_argument("--spp", type=int, help="override samples per pixel")
    land = sub.add_parser("landscape", help="redlined satellite image to a 2D park concept (guide landscape)")
    land.add_argument("image", help="local image with one continuous red site boundary")
    land.add_argument("folder", help="new output directory")
    land.add_argument("--plan", help="optional editable layout JSON in original image pixels")
    land.add_argument("--crop", nargs=4, type=int, metavar=("X", "Y", "W", "H"), help="select a source panel")
    land.add_argument("--seed", type=int, help="override planting and drawing seed")
    land.add_argument("--concept-scale", type=float, metavar="M_PER_PX",
                      help="also build a 3D study at an explicitly assumed metres per source pixel")
    land.add_argument("--width", type=int, default=1792)
    land.add_argument("--height", type=int, default=1200)
    land.add_argument("--font", help="path to a local font for labels")
    compose = sub.add_parser("compose", help="static architectural GLB to materials, site, cameras and batch plan")
    compose.add_argument("scene")
    compose.add_argument("folder", help="new study directory")
    compose.add_argument("--focus", action="append", metavar="ID=GLOB", help="focus view by node name, repeatable")
    compose.add_argument("--details", type=int, default=3, help="auto-select up to this many local views if no focus")
    compose.add_argument("--landscape", action="store_true", help="add illustrative vegetation and a separate ground")
    compose.add_argument("--light", choices=["side","day"], default="side")
    compose.add_argument("--render", choices=["draft","all"], help="optional preview pair or full batch")
    batch = sub.add_parser("batch", help="render multiple locked cameras locally, see guide batch")
    batch.add_argument("plan", help="JSON plan, paths relative to this file")
    batch.add_argument("folder", nargs="?", help="new batch folder (existing for --resume or --status)")
    batch.add_argument("--only", nargs="+", help="select camera names for a smaller batch")
    batch.add_argument("--width", type=int, help="override all selected widths")
    batch.add_argument("--spp", type=int, help="override all selected sample counts")
    batch.add_argument("--previous", help="reuse verified unchanged views from a previous batch folder")
    mode = batch.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="check inputs and budgets without writing or rendering")
    mode.add_argument("--status", action="store_true", help="verify previous results without rendering")
    mode.add_argument("--resume", action="store_true", help="resume the same request, skipping verified views")
    model = sub.add_parser('model', help='build a GLB from a component recipe, see --example')
    model.add_argument('recipe', nargs='?')
    model.add_argument('output', nargs='?')
    model.add_argument('--example', action='store_true', help='print a complete JSON assembly')
    organic = sub.add_parser('organic', help='fit attached skins to locked images and landmarks (guide organic)')
    organic.add_argument('plan')
    organic.add_argument('folder', help='new revision directory')
    organic.add_argument('--rounds', type=int, default=3)
    organic.add_argument('--character', action='store_true',
                         help='single-view character study: stop on met checks, stall, 2 sweeps or 12 trials (guide character)')
    organic.add_argument('--render', action='store_true', help='trace final locked views and requested orbit angles')
    organic.add_argument('--spp', type=int, default=64)
    softbody = sub.add_parser('softbody', help='simulate pressure, creasing and recovery on a welded skin')
    softbody.add_argument('plan')
    softbody.add_argument('folder', help='new directory for selected GLB frames and measurements')
    scan = sub.add_parser('scan', help='find suspect edges, overlap, duplicates, floating parts and uneven XY rings')
    scan.add_argument('scene')
    scan.add_argument('--max-edge', type=float, help='edge threshold in metres, default relative to each mesh')
    scan.add_argument('--ground', type=float, help='support plane Z in metres, default scene bottom')
    scan.add_argument('--budget', type=int, default=5000000, help='pair work limit, incomplete results require review')
    scan.add_argument('--report', help='new full diagnostic JSON')
    scan.add_argument('--limit', type=int, default=8)
    ref = sub.add_parser('reference', help='measure reference silhouette and profile before modeling')
    ref.add_argument('image')
    ref.add_argument('folder', help='new reference directory')
    ref.add_argument('--mask', help='same size, white object on black')
    ref.add_argument('--polygon', help='JSON array of outline pixel coordinates [x,y]')
    ref.add_argument('--threshold', type=int, default=40, help='background difference in 1..255 when estimating')
    ref.add_argument('--source', help='source citation or evidence id')
    ref.add_argument('--origin', choices=origins, help='documentary evidence, designed artwork or AI-generated image')
    ref.add_argument('--shot', help='known perspective camera JSON')
    trace = sub.add_parser('trace', help='one-step Vulkan path tracing from a static GLB, automatic framing')
    trace.add_argument('scene')
    trace.add_argument('folder', help='new reusable render project')
    trace.add_argument('--ratio', type=float, default=.625, help='height / width')
    trace.add_argument('--width', type=int, default=1920)
    trace.add_argument('--adaptive',action='store_true',help='stop stable pixels early, using --spp as the ceiling')
    trace.add_argument('--feedback',help='repair profile for automatic image diagnosis and rerendering')
    trace.add_argument('--supersample',type=int,choices=(1,2),default=1,help='native internal resolution multiplier')
    trace.add_argument('--prepare',action='store_true',help='prepare project without using the GPU')
    iteration = sub.add_parser('iterate', help='edit static GLB node transforms in a resident Rust/Vulkan scene')
    iteration.add_argument('scene', help='original GLB')
    iteration.add_argument('plan', help='JSON revisions, see tuligo guide iterate')
    iteration.add_argument('folder', help='new output directory')
    iteration.add_argument('--width', type=int, default=1920)
    iteration.add_argument('--full-recompute', action='store_true', help='reload every revision in a fresh renderer')
    iteration.add_argument('--gpu-edits', action='store_true', help='experimental resident GPU node edits for embedded UV meshes, with CPU fallback')
    _render_acceleration(iteration)
    iteration.add_argument('--serial-previews', action='store_true', help='finish checks before starting the next frame')
    iteration.add_argument('--verify', action='store_true', help='compare all mesh buffers and cold-render each exported GLB')
    compare = sub.add_parser('compare', help='compare GLB to a reference, write overlays, metrics and review sheet')
    compare.add_argument('scene')
    compare.add_argument('reference', help='output folder of tuligo reference')
    compare.add_argument('folder', help='new comparison folder')
    compare.add_argument('--previous',help='lock the previous comparison camera and measure change')
    compare.add_argument('--regions',help='JSON list of local silhouette, occupancy and edge profile checks')
    compare.add_argument('--min-iou',type=float,help='project-specific silhouette threshold in [0,1]')
    compare.add_argument('--render',action='store_true',help='include a path traced view for visual review')
    compare.add_argument('--fit',action='store_true',help='fit initial framing to reference bounds, preserving view direction and proportions')
    for cmd in (trace,compare,iteration):
        cmd.add_argument('--no-floor',action='store_true',help='omit the studio ground from path tracing')
        cmd.add_argument('--spp',type=int,default=32 if cmd is compare else 64)
        cmd.add_argument('--preset',choices=['studio','daylight','dusk'],default='studio')
        cmd.add_argument('--azimuth',type=float,default=-58.,help='camera azimuth in degrees')
        cmd.add_argument('--elevation',type=float,default=21.,help='camera elevation in degrees')
        cmd.add_argument('--lens',type=float,default=52.,help='focal length in mm')
        cmd.add_argument('--shot',help='camera JSON overrides automatic framing and angles')
        cmd.add_argument('--art',help='art JSON overrides, including materials and lighting')
    critique = sub.add_parser('critique',help='evaluate a local review sheet and list rework, no network')
    critique.add_argument('folder',help='comparison folder')
    critique.add_argument('notes',help='filled review sheet based on notes.json')
    critique.add_argument('report',help='new review report')
    job=sub.add_parser('reconstruct',help='evidence, structural checks and bounded geometry correction',
                       epilog='See tuligo guide fidelity. Without evidence, use model or trace for drafts.')
    job.add_argument('plan',nargs='?',help='JSON project plan with fixed views, coverage and tolerances')
    job.add_argument('folder',nargs='?',help='new revision folder')
    mode=job.add_mutually_exclusive_group(required=True)
    mode.add_argument('--example',action='store_true',help='print an example plan')
    mode.add_argument('--check',action='store_true',help='analyze evidence before building')
    mode.add_argument('--scene',help='audit an existing static GLB')
    mode.add_argument('--recipe',help='build and adjust a JSON model recipe')
    job.add_argument('--rounds',type=int,default=8,help='geometry search sweeps, 0 for baseline only')
    job.add_argument('--previous',help='previous revision with identical evidence and thresholds')
    job.add_argument('--budget',type=int,default=5000000,help='assembly scan work budget')
    job.add_argument('--target',choices=['calibrated','detailed','final'],help='defaults to plan intent minimum, otherwise calibrated')
    job.add_argument('--render',action='store_true',help='include diagnostic images even below final grade')
    job.add_argument('--spp',type=int,default=32)
    job.add_argument('--preset',choices=['studio','daylight','dusk'],default='studio')
    job.add_argument('--art',help='art overrides for the comparison renders')
    job.add_argument('--no-floor',action='store_true')
    accept=sub.add_parser('accept',help='verify revision evidence and decide the reconstruction grade')
    accept.add_argument('folder',help='reconstruct revision')
    accept.add_argument('notes',help='completed observations.json for this revision')
    accept.add_argument('report',help='new acceptance report')
    accept.add_argument('--target',choices=['calibrated','detailed','final'],
                        help='final requires rendered views and completed observations')
    release=sub.add_parser('deliver',help='check user-selected grade and publish only a verified model')
    release.add_argument('folder',help='reconstruction revision or cinematic production folder')
    release.add_argument('notes',help='completed observations or cinematic review for this revision')
    release.add_argument('--intent',required=True,help='original confirmed user intent')
    release.add_argument('--model',help='verify a candidate GLB against the archived model')
    release.add_argument('--production',help='production revision with model, media and source register')
    release.add_argument('--review',help='independent production observations for this revision')
    dest=release.add_mutually_exclusive_group(required=True)
    dest.add_argument('--check',action='store_true',help='evaluate without writing a package')
    dest.add_argument('--output',help='new ZIP file')
    diagnostic = sub.add_parser('diagnose',help='local mesh, support, shading and image risk checks')
    diagnostic.add_argument('scene')
    diagnostic.add_argument('--image')
    diagnostic.add_argument('--controls',help='repair profile JSON')
    diagnostic.add_argument('--plan',help='registered references for material swatches')
    diagnostic.add_argument('--art',help='current render art JSON')
    diagnostic.add_argument('--report',help='new diagnostic JSON')
    improve = sub.add_parser('improve',help='fit a GLB to fixed evidence and check the requested level')
    improve.add_argument('plan')
    improve.add_argument('scene')
    improve.add_argument('folder')
    improve.add_argument('--controls',help='sourced repair profile. See tuligo guide improve')
    improve.add_argument('--previous',help='keep earlier plan, views, tolerances and references')
    improve.add_argument('--rounds',type=int,default=6)
    improve.add_argument('--budget',type=int,default=5000000)
    improve.add_argument('--render',action='store_true',help='trace diagnostic views even if geometry is blocked')
    improve.add_argument('--spp',type=int,default=512,help='per-pixel adaptive sampling ceiling')
    improve.add_argument('--preset',choices=['studio','daylight','dusk'],default='studio')
    improve.add_argument('--art')
    improve.add_argument('--no-floor',action='store_true')


def parser(*, command=None):
    p = argparse.ArgumentParser(prog="tuligo", description="Static GLB: trace file.glb project (GPU) / preview file.glb out.png (CPU) / scan file.glb. For reconstruction use guide reconstruction.",
        epilog="Other commands (use COMMAND --help): render, " + ", ".join(TOOLS))
    p.add_argument("--version", action="version", version="Tuligo "+__version__)
    p.add_argument("--json", action="store_true", help="one UTF-8 result, may also follow the command")
    p.add_argument("--brief", metavar="NEW.json", help="before command: save complete response, print a short JSON receipt")
    sub = p.add_subparsers(dest="job", required=True)
    detail = sub.add_parser("brief", help="summarize a local JSON report or page through one section")
    detail.add_argument("path")
    detail.add_argument("--section", help="dot-separated path under the result, e.g. blockers or frames.admin")
    detail.add_argument("--offset", type=int, default=0)
    detail.add_argument("--limit", type=int, default=3)
    detail.add_argument("--group-by", choices=["kind","family"], help="rank list items by reason or component family")
    detail.add_argument("--group", help="page through one group with original record indices")
    reconstruction_commands(sub, reference_choices=command in (None, "reference"))
    from .engine.intent import OPTIONS
    director=sub.add_parser('direct',help='start here for AI hosts: visual targets and editable shot drafts')
    director.add_argument('--intent',help='saved production intent; omit to discover the contract')
    director.add_argument('--span-m',type=float,help='desired wide shot width in metres at subject')
    for flag in ('--target-m','--detail-m'):
        director.add_argument(flag,nargs=3,type=float,metavar=('X','Y','Z'),help='aim in metres, Z up')
    director.add_argument('--timeline',help='editorial beats JSON, see guide storyboard')
    director.add_argument('--previous',help='previous beats JSON to compare against --timeline')
    director.add_argument('--video-plan',help='check beats against a production plan with video keyframes')
    director.add_argument('--output',help='new camera draft or editorial review JSON')
    intent = sub.add_parser("intent", help="turn a request into a modeling brief, see guide intent")
    source = intent.add_mutually_exclusive_group(required=True)
    source.add_argument("request", nargs="?", help="original user request")
    source.add_argument("--from-file", help="previously recorded intent JSON")
    for name, choices in OPTIONS.items():
        label = {'level':'建模标准', 'style':'画面风格'}.get(name)
        help_text = ' / '.join(choices.values())
        intent.add_argument("--"+name, choices=choices, help=f'{label} · {help_text}' if label else help_text)
    intent.add_argument("--focus", action="append", help="critical feature, repeat for more")
    intent.add_argument("--output", help="save a new intent JSON for a reconstruction plan")
    from .engine.routing import BRANCHES, PRODUCTS, QUALITY
    intent.add_argument('--production',action='store_true',help='strict one-question intake for production')
    intent.add_argument('--route',choices=['precision','creative'])
    intent.add_argument('--branch',choices=BRANCHES)
    intent.add_argument('--goal',choices=['visual','reference','cinematic'],help='visual: 按画面目标验收, reference: 按证据核验, cinematic: 兼容旧项目')
    intent.add_argument('--product',action='append',choices=PRODUCTS)
    intent.add_argument('--quality',choices=QUALITY)
    intent.add_argument('--lock',action='append')
    intent.add_argument('--freedom',action='append')
    intent.add_argument('--direction')
    intent.add_argument('--reference-policy',choices=['allowed','documented','no_images'])
    pipe=sub.add_parser('pipeline',help='list providers, resume one question, preflight PLAN, or build PLAN NEW')
    pipe.add_argument('plan',nargs='?')
    pipe.add_argument('folder',nargs='?')
    pipe.add_argument('--intent',help='read a saved production conversation')
    pipe.add_argument('--verify',action='store_true',help='compare native output with an independent rebuild')
    base=pipe.add_mutually_exclusive_group()
    base.add_argument('--previous')
    base.add_argument('--master')
    prod=sub.add_parser('produce',help='build and remeasure precision or creative work, see guide production')
    prod.add_argument('plan',nargs='?')
    prod.add_argument('folder',nargs='?')
    prod.add_argument('--example',choices=['tank','planter','sofa','film-planter','film-sofa'])
    prod.add_argument('--check',action='store_true')
    prod.add_argument('--verify',action='store_true',help='compare native output with independent builds')
    for entry in (pipe,prod):
        entry.add_argument('--gpu-mesh',action='store_true',help='use Vulkan construction for supported parametric surfaces and edits')
        _render_acceleration(entry)
    parent=prod.add_mutually_exclusive_group()
    parent.add_argument('--previous',help='earlier build with the same original request')
    parent.add_argument('--master',help='base revision for a separately authorized creative branch')
    quick=sub.add_parser("preview",help="direct static GLB to PNG, Rust, no project or camera file",
        description="Direct orthographic render. Uses original geometry, embedded base color textures, lights and shadow. Keeps the GLB unchanged.",
        epilog="Example: tuligo preview part.glb view.png --width 640  (try --width 1920 --samples 2 for delivery).")
    quick.add_argument("scene")
    quick.add_argument("output",help="new PNG file")
    quick.add_argument("--width",type=int,default=720,help="pixels, 64..4096")
    quick.add_argument("--height",type=int,help="pixels, default 3/4 width")
    quick.add_argument("--samples",choices=[1,2],type=int,default=1,help="linear supersampling factor")
    quick.add_argument("--style",choices=["studio","watercolor"],default="studio",
                       help="orthographic studio lighting or watercolor washes from the mesh")
    quick.add_argument("--site-outline",action="store_true",help="outline landscape surfaces in a top-down watercolor")
    quick.add_argument("--frame-fill",type=float,default=.87,help="fit the scene to this fraction of the frame (0..1)")
    quick.add_argument("--detail",type=float,nargs=3,metavar=("X","Y","ZOOM"),
                       help="reframe around fractional image coordinates (0..1 from top left), at 1..100x")
    quick.add_argument("--turntable",action="store_true",help="front, three-quarter, side and back on one PNG, width/height per view")
    quick.add_argument("--azimuth",type=float,help="eye degrees from +X toward -glTF Z (default -58, turntable front -90)")
    quick.add_argument("--elevation",type=float,help="eye degrees above horizontal (default 26, turntable 8)")
    quick.add_argument("--light",type=float,default=-136,help="key azimuth in degrees")
    quick.add_argument("--exposure",type=float,default=1,help="linear multiplier")
    quick.add_argument("--no-floor",action="store_true",help="disable the studio ground and its shadow")
    quick.add_argument("--replace",action="store_true",help="replace only an existing PNG at the output")
    qa=sub.add_parser("validate",help="independent GLB checks: Khronos, attributes, winding, optional ground and PNG",
        epilog="Example: tuligo validate part.glb --ground 0 --image view.png --report qa.json")
    qa.add_argument("scene")
    qa.add_argument("--image",help="also decode image and measure pixel range")
    qa.add_argument("--report",help="write full checks to a new JSON file")
    qa.add_argument("--ground",type=float,help="expected lowest point in metres along glTF Y (omit for floating objects)")
    qa.add_argument("--tolerance",type=float,default=1.e-5,help="ground tolerance in metres")
    sub.add_parser("doctor", help="check tool discovery without rendering")
    sub.add_parser("guide", help="list or read bundled guides").add_argument("topic", nargs="?")
    sub.add_parser("start", help="create a timed workspace").add_argument("folder")
    e = sub.add_parser("evidence", help="extract labelled evidence and counts, no model or brief written")
    e.add_argument("files", nargs="+")
    e.add_argument("--profile",choices=["auto","generic","colonnade"],default="auto")
    c = sub.add_parser("check", help="check a general constraint file or a colonnade brief folder")
    c.add_argument("--example",action="store_true",help="print a complete example JSON for scalar constraints")
    c.add_argument("folder", nargs="?", default=".")
    c.add_argument("--assist", action="store_true",help="offer conditional ranges for assumed scalar parameters")
    i = sub.add_parser("inspect", help="measure GLB rules, --example size prints valid JSON",
        description=FRAME+" Geometric rules only. For file quality run validate.",
        epilog="tuligo inspect --example size > rules.json  |  tuligo inspect part.glb rules.json audit.json. "
               "Use --schema KIND for field meanings. Kinds: "+", ".join(RULES))
    i.add_argument("scene",nargs="?")
    i.add_argument("--example",nargs="?",const="size",metavar="KIND",help="print usable rules JSON, replace example values from the design")
    i.add_argument("--schema",nargs="?",const="",metavar="KIND",help="show rule index, or one annotated example")
    i.add_argument("--quality",action="store_true",help="also run independent static GLB checks")
    i.add_argument("rules", nargs="?")
    i.add_argument("report", nargs="?")
    i.add_argument("--lock", help="verify the sealed rule set before measuring")
    i.add_argument("--sources", help="check sealed originals in this directory, requires --lock")
    r = sub.add_parser("report", help="read existing audit results without remeasuring a scene")
    r.add_argument("path")
    r.add_argument("--rule", help="return only this rule and its measurements")
    for cmd in (c,i,r,qa):
        cmd.add_argument("--limit",type=int,default=4,help="maximum issues shown, never limits tests")
    a = sub.add_parser("assets", help="search local assets by tag")
    a.add_argument("tags", nargs="*")
    a.add_argument("--catalog", action="append", default=[])
    a.add_argument("--limit", type=int, default=5)
    a.add_argument("--verify", action="store_true")
    b = sub.add_parser("build", help="build a rectilinear colonnade from brief.json and evidence")
    b.add_argument("folder")
    b.add_argument("--revision", default="v1", help="name or auto for a free revision")
    b.add_argument("--mode", choices=["model", "preview", "full"], default="full")
    f = sub.add_parser("photo", help="render two locked views from an existing building revision")
    v = sub.add_parser("verify", help="check a full photo delivery against its base revision")
    for cmd in (f, v):
        cmd.add_argument("base")
        cmd.add_argument("out")
    for cmd in (b, f):
        cmd.add_argument("--profile", choices=["park"], help="colonnade garden")
    f.add_argument("--levels", default="4", help="0..4 or material,plant,paving,light")
    f.add_argument("--full", action="store_true", help="full resolution, default is preview")
    examples={"doctor":"doctor --json","start":"start new_project","guide":"guide general",
              "report":"report audit.json --rule R1","check":"check --example > constraints.json",
              "assets":"assets --limit 3","build":"build P --revision auto --mode model",
              "photo":"photo P/v1 P/out","verify":"verify P/v1 P/out",
              "evidence":"evidence specs.txt --profile generic"}
    for key,tail in examples.items():
        sub.choices[key].epilog="Example: tuligo "+tail
    return p


def dispatch(args):
    name = args[0] if args else ""
    if name == "render":
        return api.render(args[1:])
    if name in TOOLS:
        previous = sys.argv
        try:
            sys.argv = ["tuligo "+name, *args[1:]]
            runpy.run_module("tuligo.engine."+TOOLS[name], run_name="__main__")
        finally:
            sys.argv = previous
        return None
    params = vars(parser(command=name).parse_args(args))
    params.pop("json")
    params.pop("brief")
    job=params.pop("job")
    if job=="reconstruct":
        if params.pop("example"):
            if params["plan"] or params["folder"]:
                raise ValueError("Use reconstruct --example alone")
            from .engine.plan import example as plan_example
            return plan_example()
        if not params["plan"]:
            raise ValueError("Supply plan.json or use reconstruct --example")
    if job=="model":
        if params.pop("example"):
            if params["recipe"] or params["output"]:
                raise ValueError("Use model --example alone")
            from .modeling import example as assembly
            return assembly()
        if not params["recipe"] or not params["output"]:
            raise ValueError("Supply recipe.json output.glb or use model --example")
    if job=="check" and params.pop("example"):
        return example("check")
    if job=="inspect":
        sample,schema,quality=params.pop("example"),params.pop("schema"),params.pop("quality")
        if sample is not None or schema is not None:
            if params["scene"] or (sample is not None and schema is not None):
                raise ValueError("Use --example or --schema alone without a scene")
            return example(sample) if sample else describe(schema)
        if not params["scene"]:
            raise ValueError("Supply a GLB or use tuligo inspect --schema")
        result=api.inspect(**params)
        result["scope"]="declared geometry only" if params["rules"] else "inventory only"
        if quality:
            result["quality"]=api.validate(params["scene"],limit=params["limit"])
            result["geometry_passed"]=result["passed"]
            if not result["quality"]["passed"]:
                result["passed"]=False
            result["scope"]="quality + "+result["scope"].removesuffix(" only")
        return result
    return JOBS[job](**params)


def _output(text):
    try:
        return json.loads(text)
    except ValueError:
        return text


def main(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    if argv is None:
        for stream in (sys.stdout, sys.stderr):
            if hasattr(stream, "reconfigure"):
                stream.reconfigure(encoding="utf-8", errors="replace")
    machine = "--json" in args
    if machine:
        args.remove("--json")
    save_full = args[:1] == ["--brief"]
    report = None
    if save_full:
        machine = True
        destination = args[1] if len(args) > 1 else ""
        args = args[2:]
    start_time = time.perf_counter()
    out, err = StringIO(), StringIO()
    response = dict(schema=1, command=args[0] if args else "", version=__version__)
    code = 0
    result = None
    try:
        if save_full:
            if not destination.lower().endswith(".json") or not args:
                raise ValueError("Use tuligo --brief NEW.json COMMAND ...")
            # Reserve before dispatch: collisions must not start a costly job.
            report = open(destination, "x", encoding="utf8")
        with redirect_stdout(out), redirect_stderr(err):
            result = dispatch(args)
    except SystemExit as exc:
        code = exc.code if isinstance(exc.code, int) else int(exc.code is not None)
        if code:
            response["error"] = str(exc.code) if isinstance(exc.code, str) else (
                err.getvalue().strip() or out.getvalue().strip() or f"Exited with status {code}")
    except DesignError as exc:
        code = 1
        response.update(error=str(exc), issue=exc.issue)
    except KeyboardInterrupt:
        code, response["error"] = 130, "Interrupted"
    except Exception as exc:
        code = 1
        response["error"] = f"{type(exc).__name__}: {exc}"
    messages = [x for x in err.getvalue().splitlines() if x != "AEC release verified"]
    if response["command"] in ("direct","intent","pipeline","produce","scan","critique","compare","reconstruct","accept","deliver","diagnose","improve","trace","batch","compose","design","organic") and result and (
            result.get("review_required") or result.get("threshold_failed")):
        response.update(result=result, error="Review required. See findings or use --json.")
        code=2
    if messages and "\n".join(messages) != response.get("error"):
        response["diagnostics"] = messages
    if response["command"] == "check" and result and result.get("failed"):
        response.update(result=result,error="Declared constraints failed")
        code = 2
    if response["command"]=="validate" and result and not result["passed"]:
        response.update(result=result,error="Delivery requires review. Run with --json for details.")
        code=2
    if response["command"]=="inspect" and result and result.get("quality",{}).get("passed") is False:
        response.update(result=result,error="Independent quality checks require review. Run with --json for details.")
        code=2
    if response["command"] == "inspect" and result is not None and result.get("geometry_passed",result.get("passed")) is False:
        response["result"] = result
        response["error"] = "Geometry requires review. See "+result["report"]
        code = 2
    if not code:
        response["result"] = result if result is not None else _output(out.getvalue().strip())
    response.update(ok=not code, seconds=round(time.perf_counter()-start_time, 3))
    if report is not None:
        try:
            with report:
                json.dump(response, report, ensure_ascii=False, separators=(",", ":"))
            response = brief.receipt(response, destination)
        except (OSError, ValueError, TypeError) as exc:
            code = 1
            response = dict(schema=1, command=response["command"], ok=False,
                            error=f"Command finished but full report failed: {exc}")
    if machine:
        print(json.dumps(response, ensure_ascii=False, separators=(",", ":")))
    else:
        if response.get("diagnostics"):
            print(*messages, sep="\n", file=sys.stderr)
        if code:
            if response["command"]=='pipeline' and result and result.get('next_question'):
                print(result['next_question']['prompt'],file=sys.stderr)
            elif response["command"]=='intent' and result and result.get('next_question'):
                print(result['text'],file=sys.stderr)
            elif response["command"] in ("intent","pipeline","produce","scan","compare","critique","reconstruct","accept","deliver","diagnose","improve","trace","batch","compose","design","organic") and result:
                print(json.dumps(result,ensure_ascii=False,indent=2),file=sys.stderr)
            elif response.get("result",{}).get("quality") or response["command"]=="validate" and result:
                print(json.dumps(result.get("quality",result),ensure_ascii=False),file=sys.stderr)
            if "result" in response and "issues" in response["result"] and response["command"] not in ("validate","scan"):
                print(json.dumps(response["result"]["issues"],ensure_ascii=False),file=sys.stderr)
            if "issue" in response:
                print(json.dumps(response["issue"], ensure_ascii=False), file=sys.stderr)
            else:
                print(response["error"], file=sys.stderr)
        elif result is None:
            print(out.getvalue(), end="")
        elif isinstance(result, dict) and "text" in result:
            print(result["text"])
        else:
            print(json.dumps(result, ensure_ascii=False, indent=2))
    return code
