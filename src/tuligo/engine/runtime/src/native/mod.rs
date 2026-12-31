//! Portable, named commands. The existing positional Waterframe protocol stays private to
//! the worker and SDK. No Python interpreter, shell script or dynamic project code.
mod assembly;
mod direction;
mod fit;
mod gait;
mod geometry;
mod grading;
mod materials;
mod production;
mod protocol;
mod render;
pub(crate) mod rig;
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
  example [PROJECT.json] [--film | --paper | --walk]
  model RECIPE.json MODEL.glb
  fit PLAN.json OUTPUT_DIR
  gait PLAN.json POSES.json
  rig PROJECT.json OUTPUT_DIR [--frame N]
  inspect MODEL.glb [RULES.json [REPORT.json]]
  preview MODEL.glb OUTPUT.png [--style studio|watercolor] [--samples 1..4]
  direct --timeline BEATS.json [--previous PREVIOUS.json] [--video VIDEO.json]
  timeline VIDEO.json [POSES.json]
  trace MODEL.glb OUTPUT_DIR [--shot SHOT.json]
  animate MODEL.glb VIDEO.json OUTPUT_DIR [--mp4]
  studio PROJECT.json OUTPUT_DIR [--study | --mp4]
  film PLAN.json OUTPUT_DIR [--study | --picture-from OLD_DIR]
  film PLAN.json --plan
  mcp
Images: --width W --height H --no-floor
Static trace/studio: --stream-glb (omit working GLB copy), studio supports views[]
Waterframe: --spp N --art ART.json --library ASSET_ROOT --oidn-shared ABSOLUTE_LIBRARY
Use --json for one JSON response. Use - to read a JSON input from stdin.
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
    serde_json::to_writer_pretty(file, value).map_err(error)
}
fn video(v: &Value) -> &Value {
    v.get("video").unwrap_or(v)
}
fn capabilities() -> Value {
    json!({"engine":"Waterframe","engine_version":VERSION,"interface":"tuligo-native",
        "executable":env::current_exe().ok(),"requires_python":false,"requires_blender":false,
        "cpu":["example","model","inspect","preview","direct","timeline","film --plan","fit","gait","rig"],"vulkan_ray_tracing":["trace","animate","studio","film (3D scenes)"],
        "parts":["box","column","cylinder","beam","loft","sweep","railing","surface","relief","organic","oval","mirror","patch"],
        "materials":["glb:uv0","maps","generate","pbr_catalogs","animated factors","clay","subsurface","coat_f0","water_layer","leaf_transmission"],
        "film":{"assembly":"ffmpeg + ffprobe","timeline":["3D","video","images","PNG sequence","transitions","grade","multi-track audio"]},
        "simulation":["surface sheets","wind modes","pins","bending","stall","ground friction","biped IK","shoe contact"],
        "rig":["walk example","custom skeleton","chain and nearest-bone weights","glTF 2.0 skin","joint tracks","bone follow"],
        "fit":["fixed cameras","masks","landmarks","visibility","regions","holdout","bounded parameter search"],
        "gpu_tested":false,"shaders":"embedded","outputs":["glb","png","png_sequence","mp4"],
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
                "no-floor" if gpu || action == "preview" => true,
                "stream-glb" if matches!(action, "trace" | "studio") => true,
                "mp4" if matches!(action, "animate" | "studio") => true,
                "study" if matches!(action, "studio" | "film") => true,
                "film" | "paper" | "walk" if action == "example" => true,
                "frame" if action == "rig" => false,
                "plan" if action == "film" => true,
                "picture-from" if action == "film" => false,
                "width" | "height" if gpu || action == "preview" => false,
                "style" | "samples" if action == "preview" => false,
                "art" if gpu && action != "film" => false,
                "library" | "oidn-shared" | "spp" if gpu => false,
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
    match (action, p.len()) {
        ("doctor", 0) => Ok(capabilities()),
        ("fit", 2) => fit::run(&opt),
        ("gait", 2) => gait::run(&opt),
        ("rig", 2) => rig::run(&opt),
        ("film", 1..=2) => production::run(&opt),
        ("example", 0..=1) => {
            if ["walk", "film", "paper"]
                .iter()
                .filter(|s| opt.has(s))
                .count()
                > 1
            {
                return Err("Choose one example".into());
            }
            let project = if opt.has("walk") {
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
        ("model", 2) => {
            let data = geometry::model(&load(&p[0])?)?;
            let report = geometry::inspect(&data, None)?;
            let (doc, _) = geometry::document(&data)?;
            save(&p[1], &data)?;
            Ok(
                json!({"path":p[1],"bytes":data.len(),"bounds":report["bounds"],"triangles":report["triangles"],
                "contacts":doc["extras"]["tuligo_contacts"],"fusion":doc["extras"]["tuligo_fusion"],"delivery_allowed":false}),
            )
        }
        ("inspect", 1..=3) => {
            let rules = p.get(1).map(|s| load(s)).transpose()?;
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
        ("trace", 2) | ("animate", 3) | ("studio", 2) => render::run(action, &opt),
        _ => Err(format!(
            "Check arguments for {action}. Run tuligo-native help."
        )),
    }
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
    let mut iter = args.iter().filter(|s| *s != "--json");
    let action = iter.next().map(String::as_str).unwrap_or("help");
    let rest: Vec<_> = iter.cloned().collect();
    if action == "mcp" && rest.is_empty() {
        return Some(protocol::serve());
    }
    let machine = args.iter().any(|s| s == "--json");
    let result = match action {
        "help" | "--help" | "-h" => Ok(json!(USAGE)),
        "--version" | "version" => Ok(json!(format!("Tuligo Native · Waterframe {VERSION}"))),
        _ if rest.iter().any(|s| s == "--help") => Ok(json!(USAGE)),
        _ => run(action, &rest),
    };
    let code = match &result {
        Err(_) => 1,
        Ok(v) if v["geometry_passed"] == false || v["review_required"] == true => 2,
        _ => 0,
    };
    if machine {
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
