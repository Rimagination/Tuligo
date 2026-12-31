//! Translate a checked job to the existing Waterframe session protocol. One worker per
//! sequence isolates Vulkan state and the SDK's relative paths from the caller's cwd.
use super::*;
use glam::DVec3;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    time::Instant,
};

fn floor(out: &Path, bounds: [[f64; 3]; 2], art: &Value) -> Result<()> {
    let [lo, hi] = bounds.map(DVec3::from_array);
    let mid = (lo + hi) * 0.5;
    let span = (hi - lo).length().max(0.1);
    let mut data = vec![];
    for (u, v) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
        for a in [
            mid.x + u * span * 40.,
            mid.y + v * span * 40.,
            lo.z - span * 1e-5,
        ] {
            data.extend((a as f32).to_le_bytes());
        }
    }
    for n in [0u32, 1, 2, 0, 2, 3] {
        data.extend(n.to_le_bytes());
    }
    fs::write(out.join("floor.bin"), data).map_err(error)?;
    let studio = &art["studio_set"];
    let rgb = studio
        .get("floor_rgb")
        .cloned()
        .unwrap_or(json!([0.27, 0.285, 0.30]));
    let roughness = studio["roughness"].as_f64().unwrap_or(0.78);
    save_json(
        &out.join("context.json"),
        &json!({"meshes":[{"n":4,"file":"floor.bin","kind":"studio","mat":{"rgb":rgb,"r":roughness,"m":0.}}]}),
    )
}

fn nonempty(v: &Value) -> bool {
    v.as_object().is_some_and(|m| !m.is_empty())
}
fn worker(opt: &Options) -> Result<Command> {
    let mut cmd = Command::new(env::current_exe().map_err(error)?);
    // Do not inherit a model, library, post-processing override or shaders from another job.
    for key in [
        "AEC_RUNTIME",
        "AEC_MODEL",
        "AEC_PBR",
        "AEC_ART",
        "AEC_LIBRARY",
        "AEC_TRACE_REFERENCE",
        "PREVIEW",
        "GUIDES",
        "TULIGO_LINEAR_MIB",
        "TULIGO_TRACK_MATERIALS",
    ] {
        cmd.env_remove(key);
    }
    if let Some(s) = opt.value("oidn-shared") {
        let path = Path::new(s);
        if !cfg!(windows) || !path.is_absolute() || !path.is_file() {
            return Err("Supply an absolute, trusted standalone OIDN 2 DLL on Windows".into());
        }
        let dir = path.parent().unwrap();
        let paths = env::var_os("PATH").unwrap_or_default();
        let path_var =
            env::join_paths(std::iter::once(dir.to_owned()).chain(env::split_paths(&paths)))
                .map_err(error)?;
        cmd.env("PATH", path_var).arg("--oidn-shared").arg(path);
    }
    if let Some(path) = library(opt)? {
        cmd.env("AEC_LIBRARY", path);
    }
    Ok(cmd)
}
fn library(opt: &Options) -> Result<Option<PathBuf>> {
    let Some(path) = opt.value("library") else {
        return Ok(None);
    };
    let root = Path::new(path).canonicalize().map_err(error)?;
    if !root.join("assets").is_dir() {
        return Err("--library expects a folder containing assets/".into());
    }
    Ok(Some(root))
}
fn encode(out: &Path, fps: u64, count: usize) -> Result<()> {
    let result = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-n",
            "-v",
            "error",
            "-framerate",
            &fps.to_string(),
            "-start_number",
            "0",
            "-i",
        ])
        .arg(out.join("frames/%06d.png"))
        .args([
            "-frames:v",
            &count.to_string(),
            "-an",
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out.join("film.mp4"))
        .output()
        .map_err(|e| {
            format!(
                "FFmpeg unavailable ({e}); PNGs retained in {}",
                out.display()
            )
        })?;
    if !result.status.success() {
        return Err(format!(
            "FFmpeg: {}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    Ok(())
}
fn frame_name(i: usize) -> String {
    format!("frames/{i:06}")
}
fn prepare(poses: &[Value], art: &Value, report: &Value) -> Result<()> {
    if art.get("clay").is_some_and(|v| !v.is_boolean())
        || art
            .get("horizon_blend_deg")
            .is_some_and(|v| !v.as_f64().is_some_and(|d| (0.0..=90.).contains(&d)))
    {
        return Err("Expected boolean clay and horizon_blend_deg in 0..90".into());
    }
    let names: std::collections::HashSet<_> = report["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["name"].as_str())
        .collect();
    for (i, pose) in poses.iter().enumerate() {
        if let Some(nodes) = pose["nodes"].as_object() {
            for (name, transform) in nodes {
                if !names.contains(name.as_str()) {
                    return Err(format!(
                        "Unknown or ambiguous mesh node at frame {i}: {name}"
                    ));
                }
                let valid = transform.as_object().is_some_and(|fields| {
                    !fields.is_empty()
                        && fields.iter().all(|(channel, v)| {
                            matches!(channel.as_str(), "scale" | "rotation_deg" | "offset_m")
                                && v.as_array().is_some_and(|a| {
                                    a.len() == 3
                                        && a.iter().all(|x| {
                                            x.as_f64().is_some_and(|f| {
                                                (f as f32).is_finite()
                                                    && (channel != "scale" || f > 0.)
                                            })
                                        })
                                })
                        })
                });
                if !valid {
                    return Err(format!("Invalid transform at frame {i} for {name}: use offset_m, rotation_deg or positive scale triples"));
                }
            }
        }
        if let Some(changes) = pose["look"].as_object() {
            for key in changes.keys() {
                if !changes[key].is_number()
                    || key == "output_width"
                    || !crate::film::KEYS.contains(&key.as_str())
                        && !matches!(
                            key.as_str(),
                            "fill"
                                | "direct"
                                | "sun_angle"
                                | "warmth"
                                | "cloud_cover"
                                | "wave_time_s"
                                | "wave_phase"
                        )
                {
                    return Err(format!("Unsupported animated look channel: {key}"));
                }
            }
        }
    }
    if !art.is_object()
        || ["field_sky", "specimens", "pbr_library", "output_width"]
            .iter()
            .any(|s| art.get(s).is_some())
    {
        return Err(
            "Use standalone art settings without field_sky, specimens, pbr_library or output_width"
                .into(),
        );
    }
    Ok(())
}

// Select after solving motion: shutter history must refer to the actual previous frame,
// not the preceding sample several beats earlier.
fn studies(poses: Vec<Value>, plan: &Value) -> Result<(Vec<Value>, Vec<usize>)> {
    let ids: Vec<usize> = serde_json::from_value(plan["preview"].clone()).map_err(error)?;
    if ids.is_empty() || ids.windows(2).any(|w| w[0] >= w[1]) || ids[ids.len() - 1] >= poses.len() {
        return Err("Invalid study frame selection".into());
    }
    Ok((ids.iter().map(|&i| poses[i].clone()).collect(), ids))
}
fn run_frames(
    cmd: &mut Command,
    out: &Path,
    sheets: bool,
    skin: bool,
    poses: &[Value],
    art: &Value,
    width: u32,
    height: u32,
    spp: u32,
) -> Result<Value> {
    let editing = skin || sheets || poses.iter().any(|p| nonempty(&p["nodes"]));
    let mut queue =
        io::BufWriter::new(fs::File::create_new(out.join("queue.jsonl")).map_err(error)?);
    for (i, p) in poses.iter().enumerate() {
        let name = frame_name(i);
        let mut look = art.clone();
        if let Some(changes) = p["look"].as_object() {
            look.as_object_mut().unwrap().extend(changes.clone());
        }
        if art["clay"] != true && nonempty(&p["pbr"]) {
            materials::animate(&mut look, &p["pbr"]).map_err(|e| format!("PBR frame {i}: {e}"))?;
        }
        let file = |suffix: &str| out.join(format!("{name}-{suffix}.json"));
        save_json(&file("view"), &p["shot"])?;
        if editing {
            save_json(
                &file("nodes"),
                &p.get("nodes").cloned().unwrap_or_else(|| json!({})),
            )?;
        }
        if i == 0 {
            save_json(&out.join("art.json"), &look)?;
        } else {
            save_json(&file("art"), &look)?;
            writeln!(queue, "{}", json!(name)).map_err(error)?;
        }
    }
    queue.flush().map_err(error)?;
    drop(queue);
    cmd.current_dir(out).arg("--sobol");
    if editing {
        if !sheets && !skin {
            cmd.arg("--gpu-edits");
        }
        cmd.args(["--refit", "--frames-only"]);
        if sheets {
            cmd.arg("--sheet-frames");
        }
        if skin {
            cmd.arg("--skin-frames");
        }
    }
    cmd.arg("--sequence");
    if editing {
        cmd.arg("--edit");
    }
    cmd.arg(width.to_string())
        .arg(spp.to_string())
        .arg(frame_name(0))
        .arg("--session");
    let log = out.join("waterframe.log");
    let result = cmd
        .stdin(fs::File::open(out.join("queue.jsonl")).map_err(error)?)
        .stdout(fs::File::create_new(&log).map_err(error)?)
        .stderr(Stdio::piped())
        .output()
        .map_err(error)?;
    if !result.status.success() {
        let msg = String::from_utf8_lossy(&result.stderr);
        fs::write(out.join("worker-error.log"), &result.stderr).map_err(error)?;
        return Err(format!(
            "Waterframe {}. See {}. {}",
            result.status,
            log.display(),
            msg.chars().take(600).collect::<String>()
        ));
    }
    let mut resident = 0;
    let mut reused = 0;
    let mut first = Value::Null;
    let mut total = 0.;
    for i in 0..poses.len() {
        let name = frame_name(i);
        let path = out.join(format!("{name}.png"));
        if image::image_dimensions(&path).ok() != Some((width, height)) {
            return Err(format!(
                "Missing or incorrectly sized {}. See {} for session details.",
                path.display(),
                log.display()
            ));
        }
        let metrics = parse(&fs::read(out.join(format!("{name}.json"))).map_err(error)?)?;
        if metrics["edit"]["resident"] == true {
            resident += 1;
        }
        if metrics["retone"] == true {
            reused += 1;
        }
        total += metrics["to_png_s"].as_f64().ok_or("Missing frame time")?;
        if i == 0 {
            first = metrics;
        }
    }
    Ok(
        json!({"resident_frames":resident,"post_only_frames":reused,"to_png_s":total,
        "first_frame_s":first["to_png_s"],"denoiser":first.get("denoiser").cloned().unwrap_or(json!("waterframe"))}),
    )
}
pub(super) fn run(action: &str, opt: &Options) -> Result<Value> {
    let p = &opt.paths;
    let mut job = match action {
        "studio" => load(&p[0])?,
        "animate" => {
            let v = load(&p[1])?;
            let mut job = json!({"video":video(&v)});
            if let Some(art) = v.get("art") {
                job["art"] = art.clone();
            }
            if let Some(rig) = v.get("rig") {
                job["rig"] = rig.clone();
            }
            job
        }
        _ => json!({}),
    };
    let input = if action == "animate" { &p[1] } else { &p[0] };
    let base = origin(input)?;
    if !job.is_object() {
        return Err("Expected a project object".into());
    }
    if action != "studio" {
        job["glb"] = if p[0] == "-" {
            json!("-")
        } else {
            json!(Path::new(&p[0]).canonicalize().map_err(error)?)
        };
    }
    execute(job, &base, opt, &[])
}
pub(super) fn origin(path: &str) -> Result<PathBuf> {
    if path == "-" {
        return env::current_dir().map_err(error);
    }
    let absolute = Path::new(path).canonicalize().map_err(error)?;
    absolute
        .parent()
        .map(Path::to_owned)
        .ok_or("Expected a file".into())
}
pub(super) fn execute(
    job: Value,
    base: &Path,
    opt: &Options,
    extra_studies: &[usize],
) -> Result<Value> {
    let start = Instant::now();
    let p = &opt.paths;
    if !job.is_object() {
        return Err("Expected a project object".into());
    }
    for key in job.as_object().unwrap().keys() {
        if !matches!(
            key.as_str(),
            "model"
                | "rig"
                | "glb"
                | "art"
                | "rules"
                | "video"
                | "shot"
                | "width"
                | "height"
                | "spp"
                | "beats"
                | "floor"
                | "grade"
        ) {
            return Err(format!("Unknown project field: {key}"));
        }
    }
    let glb = match (job.get("model"), job.get("glb")) {
        (Some(recipe), None) => geometry::model(recipe)?,
        (None, Some(Value::String(path))) if path == "-" && p[0] == "-" => read("-")?,
        (None, Some(Value::String(path))) => {
            fs::read(base.join(path)).map_err(|e| format!("GLB {path}: {e}"))?
        }
        _ => return Err("Specify one model recipe or a glb file".into()),
    };
    let (glb, actor) = rig::prepare(&job, glb, 0)?;
    if let Some(take) = &actor {
        if take.report["review_required"] == true {
            return Err(format!(
                "Foot contact exceeds tolerance. Inspect with rig: {}",
                take.report["sole_check"]
            ));
        }
    }
    let report = geometry::inspect(&glb, job.get("rules"))?;
    if report["geometry_passed"] == false {
        return Ok(report);
    }
    let bounds: [[f64; 3]; 2] = serde_json::from_value(json!([
        report["bounds"]["min_m"],
        report["bounds"]["max_m"]
    ]))
    .map_err(error)?;
    let clip = job.get("video");
    let cfg = clip.unwrap_or(&job);
    if opt.has("study") && (opt.has("mp4") || job.get("beats").is_none()) {
        return Err("Use --study with a beat sheet and without --mp4".into());
    }
    if clip.is_some()
        && ["shot", "width", "height", "spp"]
            .iter()
            .any(|k| job.get(k).is_some())
    {
        return Err("Put animation camera and resolution inside video".into());
    }
    if clip.is_none() && (opt.has("mp4") || job.get("beats").is_some()) {
        return Err("MP4 and beats require video".into());
    }
    let beats = job
        .get("beats")
        .map(|b| direction::plan_beats(b, None, Some(&job)))
        .transpose()?;
    if let Some(plan) = beats
        .as_ref()
        .filter(|v| v["blockers"].as_array().is_some_and(|a| !a.is_empty()))
    {
        return Err(format!(
            "Beat sheet conflicts with video: {}",
            plan["blockers"]
        ));
    }
    if let Some(video) = clip {
        for key in video.as_object().ok_or("Expected video settings")?.keys() {
            if !matches!(
                key.as_str(),
                "fps"
                    | "width"
                    | "height"
                    | "spp"
                    | "keyframes"
                    | "shutter_deg"
                    | "sheets"
                    | "gait"
                    | "animation"
                    | "follow_bone"
            ) {
                return Err(format!("Unsupported native video setting: {key}"));
            }
        }
    }
    let w = opt.int("width", cfg, 640, 8192)?;
    let shot = opt.data("shot")?.or_else(|| job.get("shot").cloned());
    let ratio = shot
        .as_ref()
        .and_then(|s| s["height_ratio"].as_f64())
        .unwrap_or(if clip.is_some() { 9. / 16. } else { 1. });
    let h = if opt.has("width")
        && !opt.has("height")
        && cfg.get("width").is_some()
        && cfg.get("height").is_some()
    {
        let source = Options::default();
        let h = source.int("height", cfg, 0, 8192)?;
        let width = source.int("width", cfg, 0, 8192)?;
        2 * (w as f64 * h as f64 / (2. * width as f64)).round() as u32
    } else {
        opt.int("height", cfg, (w as f64 * ratio).round() as u32, 8192)?
    };
    let spp = opt.int("spp", cfg, 32, 4096)?;
    if w < 64 || h < 64 || w * h > 40_000_000 || opt.has("mp4") && (w % 2 != 0 || h % 2 != 0) {
        return Err("Use 64..8192 pixels per axis, <=40 MP, even sizes for MP4".into());
    }
    let ratio = h as f64 / w as f64;
    let mut poses = if let Some(clip) = clip {
        direction::render_timeline(clip, bounds, ratio)?
    } else {
        let pose = shot.map(|s| json!({"shot":s})).unwrap_or(json!({}));
        vec![json!({"shot":direction::camera(&pose,bounds,ratio)?})]
    };
    let mut sheets = geometry::sheets::solve(&job["model"], &job["video"], &mut poses)?;
    if let Some(take) = &actor {
        take.camera(&mut poses)?;
    }
    let mut first = poses[0]["shot"].clone();
    if (first["height_ratio"].as_f64().unwrap() * w as f64).round() as u32 != h {
        return Err("Shot aspect conflicts with output size".into());
    }
    let span = (DVec3::from_array(bounds[1]) - DVec3::from_array(bounds[0])).length();
    let mut art_root = base.to_owned();
    let mut art = if let Some(file) = opt.value("art") {
        art_root = origin(file)?;
        load(file)?
    } else if let Some(file) = job["art"].as_str() {
        let file = base.join(file);
        art_root = file.parent().ok_or("Missing art directory")?.to_owned();
        parse(&fs::read(file).map_err(error)?)?
    } else {
        job.get("art").cloned().unwrap_or_else(|| {
            json!({
                "exposure":0.89,"fill":1.25,"direct":6.4,"sun_angle":8.0,"warmth":0.15,
                "sky":1.0,"haze":0.0002,"bloom":0.03,"grain":0.02
            })
        })
    };
    if art["clay"] == true {
        for key in ["pbr", "pbr_catalogs", "subsurface", "materials"] {
            art.as_object_mut().unwrap().remove(key);
        }
    }
    prepare(&poses, &art, &report)?;
    let timeline_frames = poses.len();
    let (poses, sampled) = if opt.has("study") {
        let mut selected: std::collections::BTreeSet<usize> =
            serde_json::from_value(beats.as_ref().ok_or("Missing beats")?["preview"].clone())
                .map_err(error)?;
        selected.extend(extra_studies.iter().copied());
        let (partial, frames) = studies(poses, &json!({"preview":selected}))?;
        (partial, Some(frames))
    } else {
        (poses, None)
    };
    if art.get("ray_scale").is_none() {
        art["ray_scale"] = json!((16. / span.max(0.001)).clamp(1., 1000.));
    }
    let mut cmd = worker(opt)?;
    let grade = job.get("grade").map(grading::Grade::new).transpose()?;
    if let Some(transform) = &grade {
        transform.validate(timeline_frames)?;
    }
    let show_floor = job
        .get("floor")
        .map_or(Ok(true), |v| v.as_bool().ok_or("Expected boolean floor"))?;
    let out = PathBuf::from(p.last().unwrap());
    fs::create_dir(&out)
        .map_err(|e| format!("Use a new output directory {}: {e}", out.display()))?;
    let out = out.canonicalize().map_err(error)?;
    fs::create_dir(out.join("frames")).map_err(error)?;
    if let Some(root) = library(opt)? {
        art["pbr_library"] = json!(root);
    }
    let bindings = materials::prepare(&mut art, &art_root, &glb, &out)?;
    if let Some(path) = &bindings {
        cmd.env("AEC_PBR", path);
    }
    let slots = art["pbr"].as_object().map_or(0, |m| m.len());
    fs::write(out.join("Plant.glb"), glb).map_err(error)?;
    save_json(&out.join("inspection.json"), &report)?;
    save_json(&out.join("project.json"), &job)?;
    if let Some(beats) = beats {
        save_json(&out.join("beats.json"), &beats)?;
    }
    if show_floor
        && !opt.has("no-floor")
        && poses
            .iter()
            .all(|p| p["shot"]["eye_m"][2].as_f64().unwrap() > bounds[0][2])
    {
        floor(&out, bounds, &art)?;
        first["context"] = json!("context.json");
    }
    save_json(&out.join("shot.json"), &first)?;
    geometry::sheets::write(&mut sheets, &out, poses.len(), sampled.as_deref())?;
    if let Some(take) = &actor {
        take.save(&out, sampled.as_deref())?;
    }
    let metrics = run_frames(
        &mut cmd,
        &out,
        !sheets.is_empty(),
        actor.is_some(),
        &poses,
        &art,
        w,
        h,
        spp,
    )?;
    if let Some(grade) = &grade {
        grade.apply(
            &out.join("frames"),
            poses.len(),
            timeline_frames,
            sampled.as_deref(),
        )?;
    }
    let fps = cfg["fps"].as_u64();
    if opt.has("mp4") {
        encode(&out, fps.ok_or("Missing fps")?, poses.len())?;
    }
    let result = json!({"engine":"Waterframe","directory":p.last(),"frames":poses.len(),"fps":fps,
        "timeline_frames":timeline_frames,"sampled_frames":sampled,"simulated_sheets":sheets.len(),"rig":actor.map(|v|v.report),"pbr_slots":slots,"graded":grade.is_some(),
        "width":w,"height":h,"spp":spp,"first_png":"frames/000000.png","mp4":opt.has("mp4").then_some("film.mp4"),
        "metrics":metrics,"elapsed_s":start.elapsed().as_secs_f64(),"delivery_allowed":false});
    save_json(&out.join("manifest.json"), &result)?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn study_keeps_original_shutter_history_and_validates_transforms() {
        let poses = (0..6)
            .map(|i| json!({"shot":{"motion_from":i-1}}))
            .collect();
        let (poses, frames) = studies(poses, &json!({"preview":[0,4,5]})).unwrap();
        assert_eq!(frames, vec![0, 4, 5]);
        assert_eq!(poses[1]["shot"]["motion_from"], 3);
        let report = json!({"nodes":[{"name":"body"}]});
        for invalid in [
            json!({"body":{"scale":[0,1,1]}}),
            json!({"ghost":{"offset_m":[1,2,3]}}),
            json!({"body":{"unknown":[1,2,3]}}),
        ] {
            assert!(prepare(&[json!({"nodes":invalid})], &json!({}), &report).is_err());
        }
    }
}
