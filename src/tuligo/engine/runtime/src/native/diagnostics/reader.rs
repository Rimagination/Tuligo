//! Read the public render receipts or a phase-7 benchmark archive. No image decoding.
use super::*;
use std::collections::BTreeSet;

fn read(dir: &Path, name: &str) -> Result<Value> {
    let path = dir.join(name);
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}
fn number(v: &Value, key: &str) -> Result<usize> {
    v[key]
        .as_u64()
        .and_then(|x| usize::try_from(x).ok())
        .ok_or_else(|| format!("Missing or invalid {key}"))
}
fn seconds(v: &Value, key: &str) -> Result<Option<f64>> {
    match &v[key] {
        Value::Null => Ok(None),
        t => t
            .as_f64()
            .filter(|x| *x >= 0. && (*x * 1000.).is_finite())
            .map(Some)
            .ok_or_else(|| format!("Invalid {key}")),
    }
}
fn flag(v: &Value, key: &str) -> Result<Option<bool>> {
    match &v[key] {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(*b)),
        _ => Err(format!("Invalid {key}")),
    }
}
pub(super) fn sample(m: &Value, round: usize, index: usize) -> Result<Frame> {
    let mut stages = [None; STAGES.len()];
    for (slot, (key, _, _)) in stages.iter_mut().zip(STAGES) {
        *slot = seconds(m, key)?;
    }
    Ok(Frame {
        profile: gpu::parse_profile(&m["profile"])?,
        round,
        index,
        raster: [number(m, "width")?, number(m, "height")?, number(m, "spp")?],
        elapsed: seconds(m, "to_png_s")?.ok_or("Missing to_png_s")?,
        cpu: seconds(m, "film_and_png_s")?,
        resident: flag(&m["edit"], "resident")?,
        retone: flag(m, "retone")?,
        device: flag(&m["edit"], "device_reused")?,
        open: seconds(&m["edit"], "device_open_s")?,
        hit: flag(&m["reuse"], "program_cache_hit")?,
        pipeline: flag(&m["reuse"], "pipeline_reused")?,
        stages,
        hash: None,
    })
}

fn project(dir: &Path, label: String, manifest: &Value) -> Result<Project> {
    let count = number(manifest, "frames")?;
    if count == 0 {
        return Err("Empty render".into());
    }
    let mut frames = Vec::new();
    for i in 0..count {
        let name = format!("frames/{i:06}.json");
        let m = read(dir, &name)?;
        frames.push(sample(&m, 0, i).map_err(|e| format!("{}: {e}", dir.join(name).display()))?);
    }
    if dir.join("profile-reset.json").try_exists().map_err(error)? {
        let reset = read(dir, "profile-reset.json")?;
        if let Some(last) = frames.last_mut().filter(|f| f.profile["bytes"].is_object()) {
            last.profile["after_reset_live"] = reset["live"].clone();
        }
    }
    Ok(Project { label, frames })
}
fn render(dir: &Path) -> Result<Series> {
    let manifest = read(dir, "manifest.json")?;
    let mut projects = Vec::new();
    if let Some(entries) = manifest.get("projects") {
        for (i, entry) in entries
            .as_array()
            .ok_or("Invalid projects")?
            .iter()
            .enumerate()
        {
            // Native batch folders are fixed-width ordinals, never arbitrary paths from a receipt.
            let name = format!("{i:03}");
            if entry["directory"] != name {
                return Err(format!("Unexpected batch directory at {i}"));
            }
            let sub = dir.join(&name);
            let child = read(&sub, "manifest.json")?;
            if number(entry, "frames")? != number(&child, "frames")? {
                return Err(format!("Frame count mismatch in {name}"));
            }
            projects.push(project(
                &sub,
                entry["project"].as_str().unwrap_or(&name).to_owned(),
                &child,
            )?);
        }
        if projects.is_empty() {
            return Err("Empty batch".into());
        }
    } else {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        projects.push(project(dir, name, &manifest)?);
    }
    Ok(Series {
        projects,
        wall: seconds(&manifest, "elapsed_s")?.into_iter().collect(),
        rounds: 1,
        run: None,
    })
}
fn archive(dir: &Path, selector: Option<&str>) -> Result<Series> {
    let data = read(dir, "frames.json")?;
    let rows = data.as_array().ok_or("Expected benchmark frames array")?;
    let names = rows
        .iter()
        .map(|r| r["run"].as_str().ok_or("Missing run name"))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let run = match selector {
        Some(name) if names.contains(name) => name,
        None if names.len() == 1 => names.first().unwrap(),
        _ => {
            return Err(format!(
                "Select a benchmark run with --run or --baseline-run. Available: {names:?}"
            ))
        }
    };
    let mut groups = BTreeMap::<usize, Vec<Frame>>::new();
    let mut rounds = BTreeSet::new();
    for r in rows.iter().filter(|r| r["run"] == run) {
        let (round, p, i) = (
            number(r, "round")?,
            number(r, "project")?,
            number(r, "frame")?,
        );
        rounds.insert(round);
        let mut frame = sample(&r["metrics"], round, i)
            .map_err(|e| format!("{run} round {round}, project {p}, frame {i}: {e}"))?;
        frame.hash = r["sha256"].as_str().map(str::to_owned);
        groups.entry(p).or_default().push(frame);
    }
    // The benchmark may keep its original batch list beside the archive.
    // Labels are display-only. Never follow paths from this list.
    let labels = if dir.join("list.json").try_exists().map_err(error)? {
        let list = read(dir, "list.json")?;
        list["projects"]
            .as_array()
            .filter(|v| v.len() == groups.len())
            .cloned()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut projects = Vec::new();
    for (p, mut frames) in groups {
        if projects.len() != p {
            return Err("Missing project in archive".into());
        }
        frames.sort_by_key(|f| (f.round, f.index));
        let mut counts = BTreeMap::new();
        for f in &frames {
            let next = counts.entry(f.round).or_insert(0);
            if f.index != *next {
                return Err(format!(
                    "Missing or repeated frame in project {p}, round {}",
                    f.round
                ));
            }
            *next += 1;
        }
        if counts.len() != rounds.len() {
            return Err(format!("Missing project {p} in a round"));
        }
        projects.push(Project {
            label: labels
                .get(p)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            frames,
        });
    }
    let mut wall = Vec::new();
    if dir.join("summary.json").try_exists().map_err(error)? {
        let summary = read(dir, "summary.json")?;
        let mut seen = BTreeSet::new();
        for row in summary
            .as_array()
            .ok_or("Invalid summary")?
            .iter()
            .filter(|r| r["run"] == run)
        {
            let round = number(row, "round")?;
            let n = projects
                .iter()
                .flat_map(|p| &p.frames)
                .filter(|f| f.round == round)
                .count();
            if !rounds.contains(&round) || !seen.insert(round) || number(row, "frames")? != n {
                return Err(format!("Inconsistent summary for {run} round {round}"));
            }
            if let Some(resets) = row["resets"].as_array() {
                for (project, reset) in projects.iter_mut().zip(resets) {
                    if let Some(last) = project
                        .frames
                        .iter_mut()
                        .rev()
                        .find(|f| f.round == round && f.profile["bytes"].is_object())
                    {
                        last.profile["after_reset_live"] = reset["live"].clone();
                    }
                }
            }
            if let Some(t) = seconds(row, "wall_s")? {
                wall.push(t);
            }
        }
        if seen != rounds {
            return Err(format!("Missing round in summary for {run}"));
        }
    }
    Ok(Series {
        projects,
        rounds: rounds.len(),
        wall,
        run: Some(run.to_owned()),
    })
}
pub(super) fn load(dir: &Path, selector: Option<&str>) -> Result<Series> {
    if dir.join("manifest.json").try_exists().map_err(error)? {
        if selector.is_some() {
            return Err("Run selectors require a frames.json benchmark archive".into());
        }
        render(dir)
    } else {
        archive(dir, selector)
    }
}
