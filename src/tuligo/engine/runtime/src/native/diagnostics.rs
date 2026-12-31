//! Offline only. Measurements come from individual frames, not averaged project percentiles.
use super::*;
mod gpu;
mod reader;
mod report;
#[cfg(test)]
mod tests;

const STAGES: [(&str, &str, &str); 7] = [
    (
        "gpu_pipeline_guides_trace_copy_s",
        "光追与回传",
        "检查采样数、场景复杂度和回传量。该计时含主机等待。",
    ),
    (
        "denoise_s",
        "CPU 降噪",
        "检查线程预算、后台负载和降噪耗时。",
    ),
    (
        "tone_resize_s",
        "显色与缩放",
        "检查分辨率、镜头效果和后处理设置。",
    ),
    (
        "png_encode_s",
        "PNG 编码",
        "检查压缩任务与其他 CPU 工作的竞争。",
    ),
    ("png_write_s", "写盘", "检查输出盘负载和可用空间。"),
    (
        "cpu_wait_s",
        "后处理前等待",
        "对照同步模式，检查上一帧后处理和准备开销。",
    ),
    (
        "build_scene_s",
        "场景准备",
        "检查场景更新、分辨率变化与资源上传。",
    ),
];
struct Frame {
    profile: Value,
    round: usize,
    index: usize,
    raster: [usize; 3],
    elapsed: f64,
    cpu: Option<f64>,
    resident: Option<bool>,
    retone: Option<bool>,
    device: Option<bool>,
    open: Option<f64>,
    hit: Option<bool>,
    pipeline: Option<bool>,
    stages: [Option<f64>; STAGES.len()],
    hash: Option<String>,
}
impl Frame {
    fn warm(&self) -> bool {
        self.index > 0 && self.resident == Some(true) && self.retone == Some(false)
    }
}
struct Project {
    label: String,
    frames: Vec<Frame>,
}
struct Series {
    projects: Vec<Project>,
    wall: Vec<f64>,
    rounds: usize,
    run: Option<String>,
}

fn dist(values: impl Iterator<Item = f64>) -> Option<stats::Distribution> {
    stats::distribution(&mut values.enumerate().collect::<Vec<_>>())
}
fn timing(values: impl Iterator<Item = f64>) -> Value {
    let mut samples = values.enumerate().collect::<Vec<_>>();
    let Some(d) = stats::distribution(&mut samples) else {
        return Value::Null;
    };
    json!({"n":samples.len(),"p50_s":d.median,"p95_s":d.p95,"p99_s":d.p99,"max_s":d.max})
}
fn rate(values: impl Iterator<Item = bool>) -> Value {
    let (yes, n) = values.fold((0usize, 0usize), |(a, b), ok| (a + usize::from(ok), b + 1));
    json!({"count":yes,"observed":n,"ratio":(n>0).then(||yes as f64/n as f64)})
}

fn summarize(frames: &[&Frame]) -> Value {
    let first = frames.iter().copied().filter(|f| f.index == 0);
    let warm = frames.iter().copied().filter(|f| f.warm());
    let post = frames.iter().copied().filter(|f| f.retone == Some(true));
    let mut stages = json!({});
    for (i, (key, _, _)) in STAGES.iter().enumerate() {
        stages[*key] = timing(warm.clone().filter_map(|f| f.stages[i]));
    }
    json!({"profile":gpu::summary(frames),"frames":frames.len(),
        "first":timing(first.clone().map(|f|f.elapsed)),
        "open":timing(first.filter(|f|f.device!=Some(true)).filter_map(|f|f.open)),
        "post_only":timing(post.map(|f|f.elapsed)),
        "resident":timing(warm.clone().map(|f|f.elapsed)),
        "cpu":timing(warm.filter_map(|f|f.cpu)),"stages":stages,
        "program":rate(frames.iter().filter_map(|f|f.hit)),
        "scene_reuses":frames.iter().any(|f|f.pipeline.is_some()).then(||frames.iter().filter(|f|f.pipeline==Some(true)).count()),
        "unclassified":frames.iter().filter(|f|f.index>0 && f.retone!=Some(true) && !f.warm()).count()
    })
}
fn limit(frames: &[&Frame]) -> Option<f64> {
    if frames.len() < 5 {
        return None;
    }
    let median = dist(frames.iter().map(|f| f.elapsed))?.median;
    let mad = dist(frames.iter().map(|f| (f.elapsed - median).abs()))?.median;
    Some((2. * median).max(median + 6. * mad))
}
fn detail(p: usize, f: &Frame, threshold: Option<f64>) -> Value {
    let mut stages = json!({});
    for (i, (key, _, _)) in STAGES.iter().enumerate() {
        stages[*key] = json!(f.stages[i]);
    }
    let largest = f
        .stages
        .iter()
        .enumerate()
        .filter_map(|(i, t)| t.filter(|s| *s > 0.).map(|s| (i, s)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    json!({"profile":f.profile,"project":p,"round":f.round,"frame":f.index,"raster":f.raster,"elapsed_s":f.elapsed,
        "threshold_s":threshold,"cpu_s":f.cpu,"stages":stages,
        "largest_stage":largest.map(|(i,_)|STAGES[i].0),"advice":largest.map(|(i,_)|STAGES[i].2)})
}
fn analyze(data: &Series, threshold: Option<f64>) -> Value {
    let all: Vec<_> = data.projects.iter().flat_map(|p| p.frames.iter()).collect();
    let mut total = summarize(&all);
    total["wall"] = timing(data.wall.iter().copied());
    total["rounds"] = json!(data.rounds);
    total["run"] = json!(data.run);
    let switches = data
        .projects
        .iter()
        .skip(1)
        .flat_map(|p| &p.frames)
        .filter(|f| f.index == 0);
    total["switch"] = timing(switches.clone().map(|f| f.elapsed));
    total["device"] = rate(switches.filter_map(|f| f.device));
    let mut slow = Vec::new();
    let mut worst: Option<(usize, &Frame, Option<f64>)> = None;
    let mut projects = Vec::new();
    let mut unscored = 0;
    for (i, p) in data.projects.iter().enumerate() {
        let mut profile = summarize(&p.frames.iter().collect::<Vec<_>>());
        profile["label"] = json!(p.label);
        let mut groups = BTreeMap::<_, Vec<&Frame>>::new();
        for f in p.frames.iter().filter(|f| f.warm()) {
            groups.entry(f.raster).or_default().push(f);
        }
        let mut limits = Vec::new();
        for (raster, frames) in groups {
            let bound = threshold.or_else(|| limit(&frames));
            limits.push(json!({"raster":raster,"n":frames.len(),"threshold_s":bound}));
            if bound.is_none() {
                unscored += frames.len();
            }
            for f in frames {
                if worst.is_none_or(|(_, old, _)| old.elapsed < f.elapsed) {
                    worst = Some((i, f, bound));
                }
                if bound.is_some_and(|t| f.elapsed > t) {
                    slow.push(detail(i, f, bound));
                }
            }
        }
        profile["limits"] = json!(limits);
        projects.push(profile);
    }
    slow.sort_by(|a, b| {
        b["elapsed_s"]
            .as_f64()
            .partial_cmp(&a["elapsed_s"].as_f64())
            .unwrap()
    });
    total["projects"] = Value::Array(projects);
    total["long_frames"] = Value::Array(slow);
    total["unscored"] = json!(unscored);
    total["slowest"] = worst.map_or(Value::Null, |(i, f, t)| {
        let mut record = detail(i, f, t);
        let peers = data.projects[i]
            .frames
            .iter()
            .filter(|s| s.warm() && s.raster == f.raster);
        let increase = STAGES
            .iter()
            .enumerate()
            .filter_map(|(j, (key, label, advice))| {
                let time = f.stages[j]?;
                let values = peers
                    .clone()
                    .filter_map(|s| s.stages[j])
                    .collect::<Vec<_>>();
                if values.len() < 5 {
                    return None;
                }
                let median = dist(values.into_iter())?.median;
                (time > median).then_some((time - median, key, label, median, advice))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((extra, key, label, median, advice)) = increase {
            record["largest_increase"] =
                json!({"key":key,"label":label,"median_s":median,"extra_s":extra,"advice":advice});
        }
        record
    });
    total
}

fn check_pair(a: &Series, b: &Series) -> Result<bool> {
    if a.projects.len() != b.projects.len() {
        return Err("Different project counts".into());
    }
    let mut verified = true;
    for (p, (x, y)) in a.projects.iter().zip(&b.projects).enumerate() {
        if x.frames.len() != y.frames.len() {
            return Err(format!("Different frame counts at project {p}"));
        }
        for (f, g) in x.frames.iter().zip(&y.frames) {
            if (f.round, f.index, f.raster, f.retone, f.resident)
                != (g.round, g.index, g.raster, g.retone, g.resident)
            {
                return Err(format!(
                    "Incompatible workload at project {p}, round {}, frame {}",
                    f.round, f.index
                ));
            }
            match (&f.hash, &g.hash) {
                (Some(h), Some(k)) if h != k => {
                    return Err(format!(
                        "Different PNG hashes at project {p}, round {}, frame {}",
                        f.round, f.index
                    ))
                }
                (Some(h), Some(_)) if h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()) => {
                }
                _ => verified = false,
            }
        }
    }
    Ok(verified)
}
fn run_report(opt: &Options) -> Result<Value> {
    let threshold = opt
        .value("threshold-ms")
        .map(|s| {
            s.parse::<f64>()
                .ok()
                .map(|x| x / 1000.)
                .filter(|x| x.is_finite() && *x > 0.)
                .ok_or("Expected a positive --threshold-ms")
        })
        .transpose()?;
    if opt.has("baseline-run") && !opt.has("baseline") {
        return Err("--baseline-run requires --baseline".into());
    }
    let data = reader::load(Path::new(&opt.paths[0]), opt.value("run"))?;
    let current = analyze(&data, threshold);
    let mut output = json!({"schema":1,"unit":"seconds","threshold_s":threshold,
        "source":opt.paths[0],"current":current,
        "scope":"Host elapsed time includes waits. Optional Vulkan profile uses seconds and allocation bytes. Driver samples are estimates."});
    if let Some(dir) = opt.value("baseline") {
        let base = reader::load(Path::new(dir), opt.value("baseline-run"))?;
        output["matching_recorded_hashes"] = json!(check_pair(&data, &base)?);
        output["baseline_source"] = json!(dir);
        output["baseline"] = analyze(&base, threshold);
        output["changes"] = report::changes(&output);
    }
    Ok(output)
}
pub(super) fn run(opt: &Options) -> Result<Value> {
    let format = opt.value("format").unwrap_or("markdown");
    let result = run_report(opt)?;
    let body = match format {
        "json" if !opt.has("out") => return Ok(result),
        "json" => serde_json::to_string_pretty(&result).map_err(error)?,
        "md" | "markdown" => report::markdown(&result),
        "html" => report::html(&result),
        _ => return Err("Use --format markdown, html or json".into()),
    };
    if let Some(out) = opt.value("out") {
        save(out, body.as_bytes())?;
        Ok(json!({"output":out,"format":format,"frames":result["current"]["frames"]}))
    } else {
        Ok(Value::String(body))
    }
}
