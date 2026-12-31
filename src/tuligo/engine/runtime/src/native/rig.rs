//! Editable skeletal binding, glTF animation exchange and resident deformation.
use super::*;
use glam::{Mat4, Vec3};
mod bind;
mod glb;
mod player;
#[cfg(test)]
mod tests;
pub(crate) use player::Player;

fn fields(v: &Value, names: &[&str]) -> Result<()> {
    for k in v
        .as_object()
        .ok_or("Expected a rig settings object")?
        .keys()
    {
        if !names.contains(&k.as_str()) {
            return Err(format!("Unsupported rig field {k}"));
        }
    }
    Ok(())
}
pub(super) struct Take {
    rigged: Vec<u8>,
    controls: Value,
    pub report: Value,
    motion: Vec<Vec3>,
}
impl Take {
    pub fn save(&self, out: &Path, selected: Option<&[usize]>) -> Result<()> {
        save(&out.join("Rig.glb"), &self.rigged)?;
        let mut data = self.controls.clone();
        if let Some(ids) = selected {
            data["selected"] = json!(ids)
        }
        save_json(&out.join("playback.json"), &data)?;
        save_json(&out.join("rig-report.json"), &self.report)
    }
    pub fn camera(&self, poses: &mut [Value]) -> Result<()> {
        if self.controls.get("follow_bone").is_none() {
            return Ok(());
        }
        for (i, pose) in poses.iter_mut().enumerate() {
            if let Some(prev) = pose["shot"].get_mut("motion_from") {
                player::translate(prev, self.motion[i.saturating_sub(1)])?
            }
            player::translate(&mut pose["shot"], self.motion[i])?;
        }
        Ok(())
    }
}
pub(super) fn prepare(
    job: &Value,
    bytes: Vec<u8>,
    frame: usize,
) -> Result<(Vec<u8>, Option<Take>)> {
    let video = &job["video"];
    let animated = video.get("animation").is_some();
    let rig = job.get("rig");
    let has_joints = video["keyframes"]
        .as_array()
        .is_some_and(|keys| keys.iter().any(|k| k.get("joints").is_some()));
    if !animated && rig.is_none() {
        if has_joints || video.get("gait").is_some() || video.get("follow_bone").is_some() {
            return Err("Specify a rig with bindings, or a GLB animation".into());
        }
        return Ok((bytes, None));
    }
    if animated && (rig.is_some() || video.get("gait").is_some() || has_joints) {
        return Err("Choose one of GLB playback or new joint/gait authoring".into());
    }
    if video["sheets"]
        .as_object()
        .is_some_and(|s| s.values().any(|v| v.get("follow_s").is_some()))
        && video.get("follow_bone").is_some()
    {
        return Err("Choose just one sheet or bone as the camera target".into());
    }
    let keys = direction::timeline(video)?;
    if frame >= keys.len() {
        return Err("Pose frame exceeds clip length".into());
    }
    let generated;
    let mut fit = None;
    let rig = if let Some(c) = rig.filter(|c| c.get("human").is_some()) {
        fields(c, &["human"])?;
        if c["human"] != true {
            return Err("Expected rig.human = true".into());
        }
        let profile = geometry::human::Fit::parse(&job["model"]["human"])?;
        generated = profile.rig(video.get("gait").is_some())?;
        fit = Some(profile);
        Some(&generated)
    } else {
        rig
    };
    let (rigged, mut report) = if let Some(c) = rig {
        bind::export(&bytes, c, video, &keys, fit)?
    } else {
        (bytes, json!({"source":"glTF"}))
    };
    let mut controls = json!({"frames":keys.len(),"fps":video["fps"],"animation":video.get("animation").cloned().unwrap_or_else(||json!({}))});
    let mut offsets = Vec::new();
    if let Some(target) = video.get("follow_bone") {
        controls["follow_bone"] = target.clone();
        offsets = vec![json!({"shot":{"eye_m":[0,0,0],"target_m":[0,0,0]}}); keys.len()];
    }
    let (player, asset) = Player::decode(&rigged, &controls, &mut offsets)?;
    if let Some(check) = rig.and_then(|c| c.get("soles")) {
        let measured = player.measure_feet(&asset.doc, check, &report["gait"])?;
        report["review_required"] = json!(measured["passed"] == false);
        report["sole_check"] = measured;
    }
    for &id in player.nodes() {
        let n = &asset.doc["nodes"][id];
        if let Some(name) = n["name"].as_str() {
            if keys.iter().any(|v| v["nodes"].get(name).is_some())
                || video["sheets"].get(name).is_some()
            {
                return Err(format!("Do not transform skinned mesh {name} twice"));
            }
        }
    }
    let motion = offsets
        .iter()
        .map(|k| player::tuple(&k["shot"]["eye_m"]))
        .collect::<Result<_>>()?;
    let posed = player.bake(frame, asset)?;
    report["frames"] = json!(keys.len());
    report["fps"] = video["fps"].clone();
    report["bound_nodes"] = json!(player.nodes().len());
    report["sample_frame"] = frame.into();
    report["delivery_allowed"] = false.into();
    Ok((
        posed,
        Some(Take {
            rigged,
            controls,
            report,
            motion,
        }),
    ))
}
pub(super) fn inspect_pose(pose: &[u8], job: &Value, report: &mut Value) -> Result<Value> {
    let inspection = geometry::inspect(pose, job.get("rules"))?;
    report["geometry_passed"] = inspection["geometry_passed"].clone();
    if inspection.get("review_required").is_some() {
        report["review_required"] =
            json!(report["review_required"] == true || inspection["review_required"] == true);
    }
    if needs_review(&inspection) {
        report["inspection"] = agent::summary("inspect", &[], &inspection);
    }
    Ok(inspection)
}

pub(super) fn run(opt: &Options) -> Result<Value> {
    let file = &opt.paths[0];
    let mut job = load(file)?;
    if !job.is_object() {
        return Err("Expected a rig project object".into());
    }
    let out = Path::new(&opt.paths[1]);
    let bytes = match (job.get("model"), job.get("glb").and_then(Value::as_str)) {
        (Some(v), None) => geometry::model(v)?,
        (None, Some(v)) => fs::read(render::origin(file)?.join(v)).map_err(error)?,
        _ => return Err("Specify a model or a local GLB".into()),
    };
    if job.get("video").is_none() {
        job["video"] = json!({"fps":24,"keyframes":[{"frame":0},{"frame":1}]})
    }
    let frame = opt
        .value("frame")
        .map_or(Ok(0), |s| s.parse::<usize>().map_err(error))?;
    let (pose, take) = prepare(&job, bytes, frame)?;
    let mut take = take.ok_or("Expected rig or video.animation")?;
    let inspection = inspect_pose(&pose, &job, &mut take.report)?;
    if opt.has("check") {
        return Ok(take.report);
    }
    fs::create_dir(out).map_err(error)?;
    take.save(out, None)?;
    save(&out.join("Pose.glb"), &pose)?;
    save_json(&out.join("inspection.json"), &inspection)?;
    take.report["directory"] = json!(out);
    Ok(take.report)
}
