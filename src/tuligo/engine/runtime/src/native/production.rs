//! Shot list, timeline and approval boundary for multi-shot projects.
//! Numeric clip folders are always ours. Scene names never become file paths.
use super::*;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, time::Instant};

fn object(v: &Value, keys: &[&str], name: &str) -> Result<()> {
    for k in v
        .as_object()
        .ok_or_else(|| format!("Expected {name} object"))?
        .keys()
    {
        if !keys.contains(&k.as_str()) {
            return Err(format!("Unsupported {name} field {k}"));
        }
    }
    Ok(())
}
fn normalized(mut plan: Value, opt: &Options) -> Result<Value> {
    object(
        &plan,
        &[
            "width", "height", "fps", "spp", "scenes", "clips", "audio", "beats",
        ],
        "film",
    )?;
    let width = opt.int("width", &plan, 960, 8192)?;
    let height = if opt.has("width") && !opt.has("height") {
        let source = Options::default();
        let aspect = source.int("height", &plan, 540, 8192)? as f64
            / source.int("width", &plan, 960, 8192)? as f64;
        2 * (width as f64 * aspect / 2.).round() as u32
    } else {
        opt.int("height", &plan, 540, 8192)?
    };
    plan["width"] = width.into();
    plan["height"] = height.into();
    plan["fps"] = opt.int("fps", &plan, 24, 120)?.into();
    plan["spp"] = opt.int("spp", &plan, 16, 4096)?.into();
    if let Some(scenes) = plan.get("scenes") {
        for (name, scene) in scenes.as_object().ok_or("Expected named scenes")? {
            object(
                scene,
                &["model", "glb", "art", "rules", "floor", "rig"],
                "scene",
            )?;
            if scene.get("model").is_some() == scene.get("glb").is_some() {
                return Err(format!(
                    "Scene {name} requires one inline model or a local glb"
                ));
            }
        }
    }
    let scenes = plan["scenes"].clone();
    let fps = plan["fps"].clone();
    for (i, clip) in plan["clips"]
        .as_array_mut()
        .ok_or("Expected clips")?
        .iter_mut()
        .enumerate()
    {
        if clip.get("source").is_some() {
            object(
                clip,
                &["source", "frames", "fit", "in_frame", "transition"],
                "source clip",
            )?;
            if !clip["source"].is_string() {
                return Err("Expected local source path".into());
            }
        } else {
            object(
                clip,
                &[
                    "scene",
                    "frames",
                    "keyframes",
                    "shutter_deg",
                    "sheets",
                    "gait",
                    "follow_bone",
                    "animation",
                    "transition",
                    "spp",
                    "art",
                    "grade",
                    "floor",
                ],
                "3D clip",
            )?;
            let key = clip["scene"].as_str().ok_or("Expected scene or source")?;
            if !scenes[key].is_object() {
                return Err(format!("Unknown scene {key}"));
            }
            let keys = clip["keyframes"]
                .as_array()
                .filter(|k| k.len() >= 2)
                .ok_or("Use at least two keyframes per 3D clip")?;
            let count = keys.last().unwrap()["frame"]
                .as_u64()
                .filter(|n| *n < 100_000)
                .ok_or("Expected a last frame")?
                + 1;
            if clip.get("frames").is_some_and(|n| n != count) {
                return Err(format!(
                    "Clip {} duration conflicts with last keyframe",
                    i + 1
                ));
            }
            clip["frames"] = count.into();
            let mut v = json!({"fps":fps,"keyframes":clip["keyframes"]});
            if let Some(angle) = clip.get("shutter_deg") {
                v["shutter_deg"] = angle.clone();
            }
            direction::render_timeline(&v, [[0.; 3], [1.; 3]], height as f64 / width as f64)
                .map_err(|e| format!("Clip {}: {e}", i + 1))?;
            if let Some(grade) = clip.get("grade") {
                grading::Grade::new(grade)?.validate(count as usize)?;
            }
            if let Some(art) = clip.get("art") {
                if !art.is_object() {
                    return Err("Expected an inline clip art override".into());
                }
            }
        }
    }
    Ok(plan)
}
pub(super) fn describe(plan: Value, opt: &Options) -> Result<Value> {
    let plan = normalized(plan, opt)?;
    let mut layout = assembly::layout(&plan)?;
    layout["beats"] = json!(beat_plan(&plan, &layout)?);
    layout["delivery_allowed"] = false.into();
    layout["media_probed"] = false.into();
    Ok(layout)
}
fn beat_plan(plan: &Value, layout: &Value) -> Result<Option<Value>> {
    let Some(sheet) = plan.get("beats") else {
        return Ok(None);
    };
    let result = direction::plan_beats(sheet, None, None)?;
    if result["frames"] != layout["frames"] || result["fps"] != layout["fps"] {
        return Err(format!(
            "Beat sheet must span {} frames at {} fps after overlap",
            layout["frames"], layout["fps"]
        ));
    }
    if result["silent"] == true && layout["audio_tracks"] != 0 {
        return Err("silent=true conflicts with audio".into());
    }
    if result["review_required"] == true {
        return Err(format!("Unresolved beat sheet: {}", result["blockers"]));
    }
    Ok(Some(result))
}
fn merge(dst: &mut Value, src: &Value) {
    if let (Some(a), Some(b)) = (dst.as_object_mut(), src.as_object()) {
        for (key, v) in b {
            merge(a.entry(key).or_insert(Value::Null), v);
        }
    } else {
        *dst = src.clone();
    }
}
fn job(plan: &Value, clip: &Value, base: &Path, study: bool) -> Result<(Value, PathBuf)> {
    let mut scene = plan["scenes"][clip["scene"].as_str().unwrap()].clone();
    let mut art_root = base.to_owned();
    if let Some(path) = scene["art"].as_str() {
        let file = base
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{path}: {e}"))?;
        scene["art"] = parse(&fs::read(&file).map_err(error)?)?;
        art_root = file
            .parent()
            .ok_or("Missing parent of scene art")?
            .to_owned();
    }
    if let Some(path) = scene["glb"].as_str() {
        scene["glb"] = json!(base
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{path}: {e}"))?);
    }
    if let Some(art) = clip.get("art") {
        merge(&mut scene["art"], art);
    }
    for key in ["grade", "floor"] {
        if let Some(v) = clip.get(key) {
            scene[key] = v.clone();
        }
    }
    let mut video = json!({"fps":plan["fps"],"width":plan["width"],"height":plan["height"],
        "spp":clip.get("spp").unwrap_or(&plan["spp"]),"keyframes":clip["keyframes"]});
    if let Some(v) = clip.get("shutter_deg") {
        video["shutter_deg"] = v.clone();
    }
    for k in ["sheets", "gait", "follow_bone", "animation"] {
        if let Some(v) = clip.get(k) {
            video[k] = v.clone();
        }
    }
    if study {
        // Shot-local frame numbers keep exposure ramps and motion history intact.
        let mut beats = vec![];
        for key in clip["keyframes"].as_array().unwrap().iter().skip(1) {
            let end = key["frame"].as_u64().unwrap();
            beats.push(json!({"visual":clip["scene"],"end_frame":if end+1==clip["frames"].as_u64().unwrap(){end+1}else{end}}));
        }
        scene["beats"] = json!({"fps":plan["fps"],"beats":beats});
    }
    scene["video"] = video;
    Ok((scene, art_root))
}
fn digest(file: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(file).map_err(error)?, &mut hash).map_err(error)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn picture(plan: &Value) -> Value {
    let mut copy = plan.clone();
    let obj = copy.as_object_mut().unwrap();
    obj.remove("audio");
    obj.remove("beats");
    copy
}
fn locked(plan: &Value, root: &str) -> Result<PathBuf> {
    let root = Path::new(root);
    let old = parse(&fs::read(root.join("film-plan.json")).map_err(error)?)?;
    let receipt = parse(&fs::read(root.join("manifest.json")).map_err(error)?)?;
    let mp4 = root.join("film.mp4").canonicalize().map_err(error)?;
    if !old.is_object()
        || picture(&old) != picture(plan)
        || receipt["verified"] != true
        || receipt["sha256"] != digest(&mp4)?
        || receipt["picture_digest"] != hash_plan(&old)
    {
        return Err(
            "Locked picture has changed or its render plan differs. Render a new film.".into(),
        );
    }
    Ok(mp4)
}
fn hash_plan(plan: &Value) -> String {
    format!("{:x}", Sha256::digest(picture(plan).to_string().as_bytes()))
}
pub(super) fn run(opt: &Options) -> Result<Value> {
    let start = Instant::now();
    let file = &opt.paths[0];
    let base = render::origin(file)?;
    let study = opt.has("study");
    let prior = opt.value("picture-from");
    if opt.has("plan") && (study || prior.is_some() || opt.paths.len() != 1)
        || !opt.has("plan") && opt.paths.len() != 2
    {
        return Err("Use film PLAN.json NEW_DIR or film PLAN.json --plan".into());
    }
    if prior.is_some()
        && ["study", "oidn-shared", "library", "no-floor"]
            .iter()
            .any(|s| opt.has(s))
    {
        return Err("Locked picture must not include render options".into());
    }
    let source = load(file)?;
    if opt.has("plan") {
        return describe(source, opt);
    }
    let plan = normalized(source, opt)?;
    let layout = assembly::layout(&plan)?;
    let beats = beat_plan(&plan, &layout)?;
    let locked = prior.map(|path| locked(&plan, path)).transpose()?;
    let checked = if let Some(path) = &locked {
        assembly::preflight_remix(&plan, &base, path)?
    } else if study {
        layout
    } else {
        assembly::preflight(&plan, &base)?
    };
    let out = PathBuf::from(&opt.paths[1]);
    fs::create_dir(&out)
        .map_err(|e| format!("Use a new output directory {}: {e}", out.display()))?;
    let out = out.canonicalize().map_err(error)?;
    save_json(&out.join("film-plan.json"), &plan)?;
    save_json(&out.join("timeline.json"), &checked)?;
    if let Some(b) = &beats {
        save_json(&out.join("beats.json"), b)?;
    }
    let mut shots = vec![];
    let mut rendered = 0u64;
    let mut result = if let Some(path) = &locked {
        assembly::remix(&plan, &base, &out, path)?
    } else {
        let mut inputs = vec![];
        for (i, clip) in plan["clips"].as_array().unwrap().iter().enumerate() {
            if let Some(path) = clip["source"].as_str() {
                let path = base.join(path).canonicalize().map_err(error)?;
                inputs.push(path);
                shots.push(json!({"source":clip["source"],"frames":clip["frames"]}));
                continue;
            }
            let (scene, root) = job(&plan, clip, &base, study)?;
            let folder = format!("shot-{:03}", i + 1);
            let dest = out.join(&folder);
            let mut options = opt.clone();
            options.paths = vec![dest.to_string_lossy().into_owned()];
            for k in ["width", "height"] {
                options.flags.remove(k);
            }
            let span = &checked["clips"][i];
            let start_frame = span["start_frame"].as_u64().unwrap();
            let end_frame = span["end_frame"].as_u64().unwrap();
            let samples: Vec<usize> = beats
                .as_ref()
                .and_then(|b| b["preview"].as_array())
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .filter(|n| (start_frame..end_frame).contains(n))
                .map(|n| (n - start_frame) as usize)
                .collect();
            let report = render::execute(scene, &root, &options, &samples)
                .map_err(|e| format!("Clip {}: {e}", i + 1))?;
            if needs_review(&report) {
                save_json(&out.join("blocked.json"), &report)?;
                return Ok(
                    json!({"geometry_passed":report["geometry_passed"],"review_required":report["review_required"],
                    "clip":i+1,"report":out.join("blocked.json"),"delivery_allowed":false,"inspection":report}),
                );
            }
            rendered += report["frames"].as_u64().ok_or("No frames in shot")?;
            inputs.push(dest.join("frames"));
            shots.push(json!({"scene":clip["scene"],"folder":folder,"frames":report["frames"],
                "sampled_frames":report["sampled_frames"],"pbr_slots":report["pbr_slots"],"metrics":report["metrics"],"graded":report["graded"]}));
        }
        if study {
            checked
        } else {
            assembly::assemble(&plan, &base, &out, &inputs)?
        }
    };
    result["shots"] = json!(shots);
    result["rendered_frames"] = rendered.into();
    result["picture_locked"] = locked.is_some().into();
    result["study"] = study.into();
    result["directory"] = opt.paths[1].clone().into();
    if !study {
        result["sha256"] = digest(&out.join("film.mp4"))?.into();
        result["picture_digest"] = hash_plan(&plan).into();
    }
    result["elapsed_s"] = start.elapsed().as_secs_f64().into();
    result["delivery_allowed"] = false.into();
    save_json(&out.join("manifest.json"), &result)?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plans_drop_audio_but_preserve_shot_changes() {
        let mut p = json!({"clips":[{"source":"x.png","frames":10}],"audio":"a.wav"});
        let a = hash_plan(&p);
        p["audio"] = json!("other.wav");
        assert_eq!(hash_plan(&p), a);
        p["clips"][0]["frames"] = 11.into();
        assert_ne!(hash_plan(&p), a);
    }
    #[test]
    fn generated_clip_length_and_frame_gate() {
        let mut p = json!({"scenes":{"a":{"glb":"test.glb"}},"clips":[{"scene":"a","keyframes":[{"frame":0},{"frame":7}]}]});
        assert_eq!(
            normalized(p.clone(), &Options::default()).unwrap()["clips"][0]["frames"],
            8
        );
        p["clips"][0]["frames"] = 9.into();
        assert!(normalized(p, &Options::default()).is_err());
    }
}
