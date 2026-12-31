//! Portable, named commands. The existing positional Waterframe protocol stays private to
//! the worker and SDK. No Python interpreter, shell script or dynamic project code.
mod agent;
mod assembly;
mod bake;
mod diagnostics;
mod direction;
pub(crate) use direction::camera as checked_camera;
mod fit;
mod gait;
mod geo;
mod geometry;
mod grading;
mod materials;
mod mesh;
mod production;
mod protocol;
mod render;
pub(crate) mod rig;
mod stats;
#[cfg(test)]
mod tests;

use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    path::Path,
};
type Result<T> = std::result::Result<T, String>;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "Tuligo Native · Waterframe
  doctor
  guide [TASK]
  diagnose RENDER_DIR [--baseline DIR] [--format markdown|html|json] [--out FILE]
           [--run NAME] [--baseline-run NAME] [--threshold-ms N]
  example [PROJECT.json] [--film | --paper | --walk | --human]
  model RECIPE.json MODEL.glb
  geo PLAN.json MODEL.glb
  geo PLAN.json OUTPUT_DIR --format 3dtiles [--previous OLD_DIR]
  city PROJECT.json OUTPUT_DIR [--look day|late] [--previous OLD_DIR] [--exr]
  project MODEL.glb OUTPUT_DIR [--size N]
  bake MODEL.glb PLAN.json OUTPUT_DIR [--previous OLD_DIR]
  mesh MODEL.glb OUTPUT_DIR [--lod 0.5,0.25] [--fill N] [--islands N]
  edit MODEL.glb PLAN.json OUTPUT.glb
  session MODEL.glb [PLAN.json]   (one JSON command per line)
  fit PLAN.json OUTPUT_DIR
  gait PLAN.json POSES.json
  rig PROJECT.json OUTPUT_DIR [--frame N]
  inspect MODEL.glb [RULES.json [REPORT.json]] [--assembly]
  preview MODEL.glb OUTPUT.png [--style studio|watercolor] [--samples 1..4]
  direct --timeline BEATS.json [--previous PREVIOUS.json] [--video VIDEO.json]
  timeline VIDEO.json [POSES.json]
  trace MODEL.glb OUTPUT_DIR [--shot SHOT.json] [--exr]
  develop RENDER_DIR POST.json OUTPUT.png
  animate MODEL.glb VIDEO.json OUTPUT_DIR [--mp4]
  batch LIST.json OUTPUT_DIR [--threads N] [--overlap] [--library DIR] [--no-floor]
  studio PROJECT.json OUTPUT_DIR [--study | --mp4]
  film PLAN.json OUTPUT_DIR [--study | --picture-from OLD_DIR]
  film PLAN.json --plan
  mcp
Images: --width W --height H --no-floor
GPU profiling for batch, city, studio, trace, animate: --profile gpu|memory|full|verify
Static trace/studio: --bake PLAN.json (overlap Vulkan startup), --stream-glb (omit working GLB copy), studio supports views[]
Static display: --mode wireframe|clay|white|material|photorealistic|all
Waterframe: --spp N --art ART.json --library ASSET_ROOT --oidn-shared ABSOLUTE_LIBRARY
Use --json for one JSON response. Use - to read a JSON input from stdin.
Use --brief for a compact JSON receipt, or guide TASK --json for inputs and argv.
Use --check on supported commands for a CPU preflight with the same arguments and no output.
Output files and render directories must be new.";

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn read(path: &str) -> Result<Vec<u8>> {
    if path == "-" {
        let mut bytes = vec![];
        io::stdin().read_to_end(&mut bytes).map_err(error)?;
        Ok(bytes)
    } else {
        fs::read(path).map_err(|e| format!("{path}: {e}"))
    }
}
fn parse(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(error)
}
fn load(path: &str) -> Result<Value> {
    parse(&read(path)?).map_err(|e| format!("{path}: {e}"))
}
fn save(path: impl AsRef<Path>, bytes: &[u8]) -> Result<()> {
    let path = path.as_ref();
    let mut file = fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(bytes).map_err(error)
}
fn save_json(path: &Path, value: &Value) -> Result<()> {
    let file = fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut writer = io::BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, value).map_err(error)?;
    writer.flush().map_err(error)
}
fn video(v: &Value) -> &Value {
    v.get("video").unwrap_or(v)
}
const GPU_TASKS: &[&str] = &[
    "city",
    "trace",
    "animate",
    "studio",
    "batch",
    "film (3D scenes)",
];
const CHECK_TASKS: &[&str] = &[
    "model", "rig", "geo", "city", "studio", "trace", "animate", "batch",
];

// Measurement and human review are independent. No rules means unknown, not failure.
fn needs_review(report: &Value) -> bool {
    report["geometry_passed"] == false || report["review_required"] == true
}

fn capabilities() -> Value {
    json!({"engine":"Waterframe","engine_version":VERSION,"interface":"tuligo-native",
        "executable":env::current_exe().ok(),"requires_python":false,"requires_blender":false,
        "cpu":["guide","develop","example","model","project","bake","mesh","edit","session","geo","inspect","preview","direct","timeline","film --plan","fit","gait","rig","diagnose"],"vulkan_ray_tracing":GPU_TASKS,
        "parts":["box","column","cylinder","beam","loft","sweep","railing","surface","relief","tree","organic","oval","mirror","patch"],
        "display_modes":render::MODES,
        "bake":["orthographic six views","depth","normal","position","UV atlas","reference maps","embedded PBR","procedural finishes","swatch fit","surface cache"],
        "materials":["glb:uv0","maps","generate","pbr_catalogs","animated factors","clay","subsurface","coat_f0","water_layer","leaf_transmission"],
        "film":{"assembly":"ffmpeg + ffprobe","timeline":["3D","video","images","PNG sequence","transitions","grade","multi-track audio"]},
        "simulation":["surface sheets","wind modes","pins","bending","stall","ground friction","biped IK","shoe contact"],
        "rig":["walk example","custom skeleton","chain and nearest-bone weights","glTF 2.0 skin","joint tracks","bone follow"],
        "fit":["fixed cameras","masks","landmarks","visibility","regions","holdout","bounded parameter search","pyramid","incremental"],
        "fusion":{"backend":["auto","dense","sparse"],"surface":["smooth","feature","adaptive"]},
        "mesh":["static GLB","repair","QEM","LOD","edit","session","selection","modifier graph","undo/redo"],
        "human":["hm08","height_m","heads","build","suit","sport","finger joints","walk"],
        "geo":["OSM JSON","ASCII DEM","WGS84","3D Tiles 1.1","incremental","Midtown PBR kit","city stills"],
        "guide":["guide","--json"],"brief":true,"check":CHECK_TASKS,
        "gpu_tested":false,"shaders":"embedded","outputs":["exr","glb","3dtiles","png","png_sequence","mp4"],
        "optional":{"mp4":"ffmpeg (H.264)","denoise":"standalone OIDN 2, Win32 CUDA shared buffers"},
        "mcp":"stdio","usage":USAGE})
}
#[derive(Clone, Default)]
struct Options {
    paths: Vec<String>,
    flags: BTreeMap<String, String>,
}
impl Options {
    fn parse(action: &str, args: &[String]) -> Result<Self> {
        let mut out = Options::default();
        let gpu = matches!(action, "trace" | "animate" | "studio" | "film");
        let mut iter = args.iter().filter(|s| *s != "--json");
        while let Some(word) = iter.next() {
            let Some(key) = word.strip_prefix("--") else {
                out.paths.push(word.clone());
                continue;
            };
            let flag = match key {
                "check" if CHECK_TASKS.contains(&action) => true,
                "previous" | "look" | "spp" | "width" | "height" | "profile" | "oidn-shared"
                    if action == "city" =>
                {
                    false
                }
                "exr" if action == "city" => true,
                "format" | "out" | "baseline" | "threshold-ms" | "run" | "baseline-run"
                    if action == "diagnose" =>
                {
                    false
                }
                "profile" if matches!(action, "batch" | "studio" | "trace" | "animate") => false,
                "overlap" if action == "batch" => true,
                "threads" if gpu || action == "batch" => false,
                "library" if action == "batch" => false,
                "no-floor" if action == "batch" || gpu || action == "preview" => true,
                "bake" | "mode" if matches!(action, "trace" | "studio") => false,
                "stream-glb" if matches!(action, "trace" | "studio") => true,
                "mp4" if matches!(action, "animate" | "studio") => true,
                "study" if matches!(action, "studio" | "film") => true,
                "film" | "paper" | "walk" | "human" if action == "example" => true,
                "assembly" if action == "inspect" => true,
                "size" if action == "project" => false,
                "lod" | "fill" | "islands" if action == "mesh" => false,
                "format" | "previous" if action == "geo" => false,
                "previous" if action == "bake" => false,
                "frame" if action == "rig" => false,
                "plan" if action == "film" => true,
                "picture-from" if action == "film" => false,
                "width" | "height" if gpu || action == "preview" => false,
                "style" | "samples" if action == "preview" => false,
                "art" if gpu && action != "film" => false,
                "library" | "oidn-shared" | "spp" if gpu => false,
                "exr" if action == "trace" => true,
                "shot" if action == "trace" => false,
                "timeline" | "previous" | "video" if action == "direct" => false,
                _ => return Err(format!("Unknown option for {action}: {word}")),
            };
            let value = if flag {
                "true".to_owned()
            } else {
                iter.next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("Missing value for {word}"))?
                    .clone()
            };
            if cfg!(feature = "no-profiling") && key == "profile" {
                return Err("Profiling disabled in this benchmark build".into());
            }
            if key == "profile" && !matches!(value.as_str(), "gpu" | "memory" | "full" | "verify") {
                return Err("Use --profile gpu|memory|full|verify".into());
            }
            if out.flags.insert(key.to_owned(), value).is_some() {
                return Err(format!("Repeated {word}"));
            }
        }
        if out
            .paths
            .iter()
            .chain(out.flags.values())
            .filter(|v| *v == "-")
            .count()
            > 1
        {
            return Err("Only one stdin input per command".into());
        }
        if out.has("check") && out.has("bake") {
            return Err("--check cannot verify --bake. Check the source scene separately.".into());
        }
        Ok(out)
    }
    fn value(&self, key: &str) -> Option<&str> {
        self.flags.get(key).map(String::as_str)
    }
    fn has(&self, key: &str) -> bool {
        self.flags.contains_key(key)
    }
    fn data(&self, key: &str) -> Result<Option<Value>> {
        self.value(key).map(load).transpose()
    }
    fn int(&self, key: &str, cfg: &Value, default: u32, max: u32) -> Result<u32> {
        let value = if let Some(s) = self.value(key) {
            s.parse().ok()
        } else if let Some(v) = cfg.get(key) {
            v.as_u64().and_then(|n| u32::try_from(n).ok())
        } else {
            Some(default)
        };
        value
            .filter(|n| *n > 0 && *n <= max)
            .ok_or_else(|| format!("Expected {key} in 1..{max}"))
    }
}
fn preview(data: &[u8], output: &str, opt: &Options) -> Result<Value> {
    let w = opt.int("width", &Value::Null, 720, 8192)?;
    let h = opt.int("height", &Value::Null, w, 8192)?;
    let s = opt.int("samples", &Value::Null, 1, 4)?;
    if u64::from(w) * u64::from(h) * u64::from(s * s) > 40_000_000 {
        return Err("Preview too large including supersampling".into());
    }
    let style = opt.value("style").unwrap_or("studio");
    if !matches!(style, "studio" | "watercolor") {
        return Err("Use studio or watercolor".into());
    }
    let (points, materials) = geometry::proof_mesh(data)?;
    if points.is_empty() {
        return Err("No visible triangles".into());
    }
    let arg = json!({"materials":materials,"textures":[],"width":w,"height":h,"samples":s,
        "azimuth":-58,"elevation":21,"light":-136,"floor":!opt.has("no-floor"),
        "exposure":1,"style":style,"site_outline":false});
    let rgb = crate::glance::render(&arg, &points);
    let file = fs::File::create_new(output).map_err(error)?;
    let mut writer = io::BufWriter::new(file);
    rgb.write_to(&mut writer, image::ImageOutputFormat::Png)
        .map_err(error)?;
    writer.flush().map_err(error)?;
    Ok(
        json!({"path":output,"width":w,"height":h,"style":style,"device":"cpu","materials":"opaque base factors","delivery_allowed":false}),
    )
}
fn run(action: &str, args: &[String]) -> Result<Value> {
    let opt = Options::parse(action, args)?;
    let p = &opt.paths;
    let check = opt.has("check");
    let arity = if action == "animate" { 3 } else { 2 };
    if check && p.len() == arity {
        let path = Path::new(&p[arity - 1]);
        if path.try_exists().map_err(error)? {
            return Err(format!("Output already exists: {}", path.display()));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            if !dir.is_dir() {
                return Err(format!("Missing output directory: {}", dir.display()));
            }
        }
    }
    let mut value = match (action, p.len()) {
        ("doctor", 0) => Ok(capabilities()),
        ("guide", 0..=1) => agent::guide(p.first().map(String::as_str)),
        ("edit", 3) => mesh::author::batch(&p[0], &p[1], &p[2]),
        ("diagnose", 1) => diagnostics::run(&opt),
        ("fit", 2) => fit::run(&opt),
        ("gait", 2) => gait::run(&opt),
        ("rig", 2) => rig::run(&opt),
        ("film", 1..=2) => production::run(&opt),
        ("example", 0..=1) => {
            if ["walk", "film", "paper", "human"]
                .iter()
                .filter(|s| opt.has(s))
                .count()
                > 1
            {
                return Err("Choose one example".into());
            }
            let project = if opt.has("human") {
                geometry::human::example()?
            } else if opt.has("walk") {
                parse(include_bytes!("walk.json"))?
            } else if opt.has("paper") {
                parse(include_bytes!("paper.json"))?
            } else if opt.has("film") {
                parse(include_bytes!("film.json"))?
            } else {
                parse(include_bytes!("studio.json"))?
            };
            if let Some(path) = p.first() {
                save_json(Path::new(path), &project)?;
                Ok(json!({"path":path}))
            } else {
                Ok(project)
            }
        }
        ("project", 2) => bake::project(&opt),
        ("bake", 3) => bake::run(&opt),
        ("mesh", 2) => mesh::run(&opt),
        ("geo", 2) => geo::run(&opt),
        ("city", 2) => geo::city::run(&opt),
        ("model", 2) => {
            let data = geometry::model(&load(&p[0])?)?;
            let report = geometry::inspect(&data, None)?;
            if check {
                Ok(report)
            } else {
                let (doc, _) = geometry::document(&data)?;
                save(&p[1], &data)?;
                Ok(
                    json!({"path":p[1],"bytes":data.len(),"bounds":report["bounds"],"triangles":report["triangles"],
                    "contacts":doc["extras"]["tuligo_contacts"],"fusion":doc["extras"]["tuligo_fusion"],"delivery_allowed":false}),
                )
            }
        }
        ("inspect", 1..=3) => {
            let mut rules = p.get(1).map(|s| load(s)).transpose()?;
            if opt.has("assembly") {
                let cfg = rules.get_or_insert_with(|| json!({"metres_per_unit":1,"rules":[]}));
                cfg.as_object_mut()
                    .ok_or("Expected inspection rules object")?
                    .entry("assembly")
                    .or_insert_with(|| json!({}));
            }
            let report = geometry::inspect(&read(&p[0])?, rules.as_ref())?;
            if let Some(path) = p.get(2) {
                save_json(Path::new(path), &report)?;
            }
            Ok(report)
        }
        ("preview", 2) => preview(&read(&p[0])?, &p[1], &opt),
        ("direct", 0) => {
            let beats = opt
                .data("timeline")?
                .ok_or("Expected --timeline BEATS.json")?;
            let video = opt.data("video")?.map(|v| {
                if v.get("video").is_some() {
                    v
                } else {
                    json!({"video":v})
                }
            });
            direction::plan_beats(&beats, opt.data("previous")?.as_ref(), video.as_ref())
        }
        ("timeline", 1..=2) => {
            let poses = direction::timeline(video(&load(&p[0])?))?;
            if let Some(path) = p.get(1) {
                save_json(Path::new(path), &json!(poses))?;
                Ok(json!({"path":path,"frames":poses.len()}))
            } else {
                Ok(json!({"poses":poses,"frames":poses.len()}))
            }
        }
        ("develop", 3) => {
            crate::film::aov::develop(Path::new(&p[0]), load(&p[1])?, Path::new(&p[2]))
        }
        ("batch", 2) => render::batch(&opt),
        ("trace", 2) | ("animate", 3) | ("studio", 2) => render::run(action, &opt),
        _ => Err(format!(
            "Check arguments for {action}. Run tuligo-native help."
        )),
    }?;
    if check {
        value["checked_only"] = json!(true);
        value["delivery_allowed"] = json!(false);
    }
    Ok(value)
}
pub fn dispatch(args: &[String]) -> Option<i32> {
    let first = args.first().map(String::as_str);
    let renamed = env::current_exe()
        .ok()
        .and_then(|p| p.file_stem()?.to_str().map(|s| s.starts_with("tuligo")))
        .unwrap_or(false);
    // Preserve all low-level SDK flags and the numeric worker interface.
    if first.is_none() && !renamed
        || first.is_some_and(|s| {
            s.parse::<u32>().is_ok()
                || matches!(
                    s,
                    "--study-oidn"
                        | "--oidn-shared"
                        | "--sobol"
                        | "--gpu-edits"
                        | "--refit"
                        | "--frames-only"
                        | "--sequence"
                        | "--edit"
                        | "--edit-check"
                        | "--sheet"
                        | "--softbody"
                        | "--fuse-skin"
                        | "--pipeline"
                        | "--forge"
                        | "--forge-gpu"
                        | "--bake-pbr"
                        | "--design"
                        | "--assemble"
                        | "--post-fields"
                )
        })
    {
        return None;
    }
    let brief = args.iter().any(|s| s == "--brief");
    let mut iter = args.iter().filter(|s| *s != "--json" && *s != "--brief");
    let action = iter.next().map(String::as_str).unwrap_or("help");
    let mut rest: Vec<_> = iter.cloned().collect();
    if !brief && action == "mcp" && rest.is_empty() {
        return Some(protocol::serve());
    }
    if !brief
        && action == "session"
        && (1..=2).contains(&rest.len())
        && !rest.iter().any(|s| s.starts_with('-'))
    {
        return Some(mesh::author::serve(&rest));
    }
    let machine = brief || args.iter().any(|s| s == "--json");
    if machine && action == "diagnose" && !rest.iter().any(|s| s == "--format") {
        rest.extend(["--format".into(), "json".into()]);
    }
    let result = match action {
        "help" | "--help" | "-h" => Ok(json!(USAGE)),
        "--version" | "version" => Ok(json!(format!("Tuligo Native · Waterframe {VERSION}"))),
        _ if rest.iter().any(|s| s == "--help") => Ok(json!(USAGE)),
        _ => run(action, &rest),
    };
    let code = match &result {
        Err(_) => 1,
        Ok(v) if needs_review(v) => 2,
        _ => 0,
    };
    if brief {
        println!("{}", agent::receipt(action, &rest, &result, code));
    } else if machine {
        println!(
            "{}",
            json!({"schema":1,"command":action,"version":VERSION,"ok":code==0,
            "result":result.as_ref().ok(),"error":result.as_ref().err()})
        );
    } else {
        match result {
            Ok(Value::String(s)) => println!("{s}"),
            Ok(v) => println!("{v:#}"),
            Err(e) => eprintln!("{e}"),
        }
    }
    Some(code)
}
