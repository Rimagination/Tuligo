//! Fixed-camera silhouette fitting. Only declared continuous recipe values
//! change. Rebuild and verify the winning recipe through the native GLB exporter.
use super::{error, geometry, load, parse, save_json, Options, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::Path,
};

mod board;
mod input;
mod project;
pub(super) use project::Camera;
mod score;
mod search;
#[cfg(test)]
mod tests;

fn fields(obj: &Value, keys: &[&str]) -> Result<()> {
    for k in obj.as_object().ok_or("expected object")?.keys() {
        if !keys.contains(&k.as_str()) {
            return Err(format!("unsupported fit field {k}"));
        }
    }
    Ok(())
}
fn text<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    obj[key]
        .as_str()
        .filter(|x| !x.trim().is_empty())
        .ok_or_else(|| format!("expected nonempty {key}"))
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| "expected finite number".to_string())
}
fn field(obj: &Value, key: &str, default: f64) -> Result<f64> {
    obj.get(key).map_or(Ok(default), number)
}
fn integer(obj: &Value, key: &str, default: usize, min: usize, max: usize) -> Result<usize> {
    let Some(v) = obj.get(key) else {
        return Ok(default);
    };
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("expected integer {key} in {min}..{max}"))
}
fn items<'a>(obj: &'a Value, key: &str) -> Result<&'a [Value]> {
    match obj.get(key) {
        None => Ok(&[]),
        Some(v) => v
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("expected {key} array")),
    }
}
struct View {
    name: String,
    w: usize,
    h: usize,
    camera: project::Camera,
    source: Value,
    holdout: bool,
    minimum: f64,
    checks: score::Checks,
    target: Vec<u8>,
}
struct Job {
    views: Vec<View>,
    rules: Option<Value>,
    named: bool,
}

#[derive(Debug)]
struct Evaluation {
    scores: Vec<score::Score>,
    loss: f64,
    mean_iou: f64,
}
impl Evaluation {
    fn improves(&self, old: &Self) -> bool {
        // An aggregate win cannot buy a new failure or regress another view.
        self.loss < old.loss - 1e-10
            && self.scores.iter().zip(&old.scores).all(|(a, b)| {
                a.loss <= b.loss + 1e-10
                    && a.iou >= b.iou - 1e-10
                    && a.failures.iter().all(|key| b.failures.contains(key))
            })
    }
}
impl Job {
    fn mesh(&self, glb: &[u8]) -> Result<project::Mesh> {
        let mesh = project::Mesh::read(glb, self.rules.as_ref(), self.named)?;
        if let Some(report) = &mesh.audit {
            if report["geometry_passed"] != true {
                return Err("geometry contract failed".into());
            }
        }
        Ok(mesh)
    }
}

struct Search {
    recipe: Value,
    selected: Evaluation,
    history: Value,
}
fn optimize(
    job: &Job,
    mut recipe: Value,
    mut slots: Vec<input::Slot>,
    rounds: usize,
    limit: usize,
    initial: &[u8],
    settings: search::Settings,
) -> Result<Search> {
    let (mut evaluator, mut selected) =
        search::Evaluator::new(job, &recipe, &slots, &settings, initial)?;
    let mut previous_stride = 0;
    let mut moves = Vec::new();
    let mut trials = Vec::new();
    let mut sweeps = 0;
    let mut stop = if slots.is_empty() || rounds == 0 {
        "baseline_only"
    } else {
        "round_limit"
    };
    for round in 1..=rounds {
        if slots.is_empty() {
            break;
        }
        if selected.loss < 1e-10 {
            stop = "exact_match";
            break;
        }
        let stride = settings.stride(round, rounds);
        if stride != previous_stride {
            evaluator.set_level(stride);
            previous_stride = stride;
        }
        let prior = trials.len();
        sweeps = round;
        for slot in &mut slots {
            let start = slot.value(&recipe)?;
            let base = evaluator.base(slot.index);
            let mut choice = start;
            for sign in [-1., 1.] {
                if trials.len() >= limit {
                    break;
                }
                let value = (start + sign * slot.step).clamp(slot.min, slot.max);
                if value == start {
                    continue;
                }
                let mut trial = json!({"round":round,"stride":stride,"part":slot.part,"path":slot.path,"before":start,"value":value});
                slot.set(&mut recipe, value)?;
                let result = evaluator.try_part(&recipe, slot.index, base.as_ref(), &mut trial);
                match result {
                    Ok(None) => {}
                    Ok(Some(candidate)) => {
                        trial["mean_iou"] = json!(candidate.score.mean_iou);
                        trial["loss"] = json!(candidate.score.loss);
                        if candidate.score.improves(&selected) {
                            selected = evaluator.accept(slot.index, candidate);
                            choice = value;
                        }
                    }
                    Err(e) => {
                        trial["rejected"] = json!(e);
                    }
                }
                trials.push(trial);
            }
            slot.set(&mut recipe, choice)?;
            if choice == start {
                // Refine stalled axes while letting other axes cover their entire range.
                slot.step *= 0.5;
            } else {
                moves.push(json!({"round":round,"part":slot.part,"path":slot.path,"before":start,"after":choice,
                    "loss":selected.loss,"mean_iou":selected.mean_iou}));
            }
            if trials.len() >= limit {
                break;
            }
        }
        if trials.len() >= limit {
            stop = "trial_limit";
            break;
        }
        if trials.len() == prior {
            stop = "precision_limit";
            break;
        }
    }
    let history = json!({"optimization":evaluator.report(&settings),"rounds":sweeps,"stop":stop,"moves":moves,"trials":trials});
    Ok(Search {
        recipe,
        selected,
        history,
    })
}

fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(data))
        .map_err(error)
}

fn execute(plan: &Path, out: &Path) -> Result<Value> {
    if out.try_exists().map_err(error)? {
        return Err("fit requires a new output directory".into());
    }
    let root = plan.parent().unwrap_or_else(|| Path::new("."));
    let cfg = load(plan.to_str().ok_or("invalid plan path")?)?;
    fields(
        &cfg,
        &[
            "recipe",
            "views",
            "rounds",
            "max_trials",
            "adjust",
            "rules",
            "incremental",
            "pyramid",
        ],
    )?;
    let settings = search::Settings::parse(&cfg)?;
    let recipe = input::object(root, &cfg["recipe"])?;
    let rounds = integer(&cfg, "rounds", 6, 0, 32)?;
    let limit = integer(&cfg, "max_trials", 512, 1, 1024)?;
    let slots = input::slots(&cfg, &recipe)?;
    let views = input::views(&cfg, root)?;
    let rules = cfg
        .get("rules")
        .map(|s| input::object(root, s))
        .transpose()?;
    let named = views
        .iter()
        .any(|v| !v.checks.landmarks.is_empty() || !v.checks.visible.is_empty());
    let job = Job {
        views,
        rules,
        named,
    };
    let initial = geometry::model(&recipe)?;
    let Search {
        recipe,
        selected,
        history,
    } = optimize(&job, recipe, slots, rounds, limit, &initial, settings)?;
    let edited = serde_json::to_vec_pretty(&recipe).map_err(error)?;
    // Rebuild from exactly the JSON that will be saved. Detect any mismatch
    // between the selected trial and what a downstream user can reproduce.
    let final_glb = geometry::model(&parse(&edited)?)?;
    // Keep a single expanded triangle buffer in memory even for a large scene.
    let originals = {
        let a = job.mesh(&initial)?;
        job.views
            .iter()
            .map(|view| a.raster(view))
            .collect::<Result<Vec<_>>>()?
    };
    let b = job.mesh(&final_glb)?;
    let mut training = selected.scores.iter();
    let mut report_views = Vec::new();
    let mut failures = Vec::new();
    if b.audit.as_ref().is_some_and(super::needs_review) {
        failures.push("geometry/assembly".to_owned());
    }
    let mut sums = [[0.; 3]; 2];
    let mut boards = Vec::new();
    for (i, (v, before)) in job.views.iter().zip(originals).enumerate() {
        let after = b.raster(v)?;
        let first = score::score(v, &before);
        let last = score::score(v, &after);
        if !v.holdout && training.next().is_none_or(|s| s.details != last.details) {
            return Err(format!(
                "{}: exported geometry differs from selected trial",
                v.name
            ));
        }
        for key in &last.failures {
            failures.push(format!("{}/{key}", v.name));
        }
        let s = &mut sums[v.holdout as usize];
        s[0] += first.iou;
        s[1] += last.iou;
        s[2] += 1.;
        let board = format!("view-{}.png", i + 1);
        report_views.push(
            json!({"name":v.name,"holdout":v.holdout,"reference":v.source,"min_iou":v.minimum,
            "board":board,"before":first.details,"after":last.details}),
        );
        boards.push((board, before.mask, after.mask, [first.iou, last.iou]));
    }
    let summary = |[before, after, n]: [f64; 3]| {
        if n > 0. {
            json!({"views":n as usize,"before_iou":before/n,"after_iou":after/n,"delta_iou":(after-before)/n})
        } else {
            Value::Null
        }
    };
    let result = json!({"output":out,"recipe":out.join("recipe.json"),"model":out.join("model.glb"),"report":out.join("report.json"),
        "model_sha256":input::digest(&final_glb),"initial_sha256":input::digest(&initial),
        "training":summary(sums[0]),"holdout":summary(sums[1]),"views":report_views,
        "moves":items(&history,"moves")?.len(),"trials":items(&history,"trials")?.len(),"rounds":history["rounds"],"stop":history["stop"],
        "optimization":history["optimization"],"fixed_cameras":true,"failures":failures,"checks_passed":failures.is_empty(),"review_required":!failures.is_empty(),
        "geometry_passed":b.audit.as_ref().map(|r|&r["geometry_passed"]),"delivery_allowed":false});
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(error)?;
    }
    fs::create_dir(out).map_err(error)?;
    write_new(&out.join("initial.glb"), &initial)?;
    write_new(&out.join("recipe.json"), &edited)?;
    write_new(&out.join("model.glb"), &final_glb)?;
    if let Some(audit) = b.audit {
        save_json(&out.join("measurements.json"), &audit)?;
    }
    for (view, (file, before, after, scores)) in job.views.iter().zip(boards) {
        board::save(&out.join(file), view, &before, &after, scores)?;
    }
    save_json(&out.join("history.json"), &history)?;
    save_json(&out.join("report.json"), &result)?;
    Ok(result)
}

pub(super) fn run(opt: &Options) -> Result<Value> {
    if opt.paths.len() != 2 || opt.paths.iter().any(|p| p == "-") {
        return Err("use fit PLAN.json NEW_DIRECTORY".into());
    }
    execute(Path::new(&opt.paths[0]), Path::new(&opt.paths[1]))
}
