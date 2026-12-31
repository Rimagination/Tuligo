//! Editorial timing and camera poses. A sparse study never authorizes delivery.
use glam::DVec3;
use serde_json::{json, Value};
use std::collections::BTreeSet;

use crate::integrations::motion;

const LIMIT: u64 = 100_000;
const ORBIT: [&str; 3] = ["azimuth", "elevation", "lens"];
const CHANNELS: [&str; 4] = ["nodes", "look", "pbr", "joints"];

fn fields(v: &Value, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}

fn fps(data: &Value) -> Result<u64, String> {
    data["fps"]
        .as_u64()
        .filter(|f| (1..=120).contains(f))
        .ok_or_else(|| "Specify integer fps in 1..120".into())
}

// Use the shortest round-trip decimal representation as the time base. Rounding
// binary seconds directly can turn an exact reading duration into an extra frame.
fn frames(seconds: &Value, rate: u64, minimum: bool) -> Result<u64, String> {
    let s = seconds
        .as_f64()
        .filter(|s| (0.0..=100_000.0).contains(s))
        .ok_or("Use finite nonnegative seconds within the timeline")?;
    if s < 1e-10 {
        return Ok(u64::from(minimum && s > 0.0));
    }
    let decimal = s.to_string();
    let (whole, frac) = decimal.split_once('.').unwrap_or((&decimal, ""));
    let unit = 10u128.pow(frac.len() as u32);
    let ticks = format!("{whole}{frac}")
        .parse::<u128>()
        .map_err(|e| e.to_string())?;
    let offset = if minimum { unit - 1 } else { unit / 2 };
    Ok(((ticks * rate as u128 + offset) / unit) as u64)
}

fn sheet(source: &Value) -> Result<Value, String> {
    if !fields(source, &["fps", "message", "silent", "beats"]) {
        return Err("Expected fps and beats, with optional message and silent".into());
    }
    let rate = fps(source)?;
    let beats = source["beats"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("Supply at least one beat")?;
    let silent = source
        .get("silent")
        .unwrap_or(&Value::Bool(false))
        .as_bool()
        .ok_or("Use boolean silent")?;
    let message = source
        .get("message")
        .map_or(Some(""), Value::as_str)
        .ok_or("Use a text message")?;
    let mut start = 0u64;
    let mut rows = Vec::new();
    let mut blockers = Vec::new();
    let mut preview = BTreeSet::new();
    for (idx, beat) in beats.iter().enumerate() {
        let i = idx + 1;
        if !fields(
            beat,
            &[
                "visual",
                "camera",
                "sound",
                "check",
                "end_s",
                "end_frame",
                "hit_s",
                "read_s",
            ],
        ) {
            return Err(format!("Unknown beat fields at beat {i}"));
        }
        if silent && beat.get("sound").is_some() {
            return Err(format!("Beat {i} contradicts silent=true"));
        }
        let end = match (beat.get("end_s"), beat.get("end_frame")) {
            (Some(s), None) => frames(s, rate, false)?,
            (None, Some(n)) => n.as_u64().ok_or("Use an integer end_frame")?,
            _ => {
                return Err(format!(
                    "Beat {i} needs exactly one of end_s or exclusive end_frame"
                ))
            }
        };
        if end <= start || end > LIMIT {
            return Err(format!(
                "Beat {i} collapses or exceeds the {LIMIT}-frame limit"
            ));
        }
        let hit = beat
            .get("hit_s")
            .map(|s| frames(s, rate, false))
            .transpose()?;
        let mut samples = BTreeSet::from([start, (start + end) / 2, end - 1]);
        if let Some(h) = hit {
            if !(start..end).contains(&h) {
                return Err(format!("Beat {i} hit_s must fall inside its frame range"));
            }
            samples.extend(start.max(h.saturating_sub(1))..end.min(h + 2));
        }
        let need = beat
            .get("read_s")
            .map(|s| frames(s, rate, true))
            .transpose()?
            .unwrap_or(0);
        let available = end - hit.unwrap_or(start);
        if need > available {
            blockers.push(json!({"beat":i,"issue":"reading_time","missing_frames":need-available}));
        }
        let mut row =
            json!({"start":start,"stop":end,"hit":hit,"read_frames":need,"preview":samples});
        for key in ["visual", "camera", "sound", "check"] {
            if key == "visual" || beat.get(key).is_some() {
                if beat[key].as_str().is_none_or(|s| s.trim().is_empty()) {
                    return Err(format!("Beat {i} needs a visual and nonempty descriptions"));
                }
                row[key] = beat[key].clone();
            }
        }
        rows.push(row);
        preview.extend(samples);
        start = end;
    }
    Ok(
        json!({"fps":rate,"silent":silent,"message":message,"frames":start,"beats":rows,
        "blockers":blockers,"preview":preview,"schema":1,"stage":"storyboard",
        "delivery_allowed":false,"guide":"tuligo guide storyboard"}),
    )
}

fn changes(old: &Value, new: &Value) -> Value {
    let a = old["beats"].as_array().unwrap();
    let b = new["beats"].as_array().unwrap();
    if old["fps"] != new["fps"]
        || a.len() != b.len()
        || a.iter().zip(b).any(|(x, y)| x["stop"] != y["stop"])
    {
        return json!({"scope":"retime","preview":new["preview"]});
    }
    let (mut picture, mut sound, mut review) = (Vec::new(), Vec::new(), Vec::new());
    let mut samples = BTreeSet::new();
    for (idx, (x, y)) in a.iter().zip(b).enumerate() {
        if ["visual", "camera", "hit"].iter().any(|&k| x[k] != y[k]) {
            picture.push(idx + 1);
        }
        if x["sound"] != y["sound"] || old["silent"] != new["silent"] {
            sound.push(idx + 1);
        }
        if x != y || old["message"] != new["message"] || old["silent"] != new["silent"] {
            review.push(idx + 1);
            samples.extend(
                y["preview"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_u64),
            );
            samples.insert(y["start"].as_u64().unwrap().saturating_sub(1));
            samples.insert(
                y["stop"]
                    .as_u64()
                    .unwrap()
                    .min(new["frames"].as_u64().unwrap() - 1),
            );
        }
    }
    let scope = match (picture.is_empty(), sound.is_empty(), review.is_empty()) {
        (false, false, _) => "picture_and_sound",
        (false, true, _) => "picture",
        (true, false, _) => "sound",
        (true, true, false) => "review",
        _ => "unchanged",
    };
    json!({"scope":scope,"picture":picture,"sound":sound,"review":review,"preview":samples})
}

pub fn plan_beats(
    source: &Value,
    previous: Option<&Value>,
    video_plan: Option<&Value>,
) -> Result<Value, String> {
    let mut result = sheet(source)?;
    if let Some(prev) = previous {
        result["changes"] = changes(&sheet(prev)?, &result);
    }
    if let Some(plan) = video_plan {
        let video = &plan["video"];
        let keys = video["keyframes"]
            .as_array()
            .filter(|v| !v.is_empty() && v.iter().all(Value::is_object))
            .ok_or("Supply video.keyframes as a list of keyframe objects")?;
        let last = result["frames"].as_u64().unwrap() - 1;
        if video["fps"] != result["fps"] || keys.last().unwrap()["frame"] != last {
            let issue = json!({"issue":"video_timing","expected_fps":result["fps"],"expected_last_frame":last});
            result["blockers"].as_array_mut().unwrap().push(issue);
        } else {
            let mut samples: BTreeSet<_> = result["preview"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_u64)
                .collect();
            let cuts = cuts(keys);
            for &c in &cuts {
                samples.insert(c.saturating_sub(1));
                samples.insert(c);
            }
            let poses = sample(video, Some(&samples))?;
            result["preview"] = json!(samples);
            result["cuts"] = json!(cuts);
            result["studies"] = Value::Array(
                samples
                    .into_iter()
                    .zip(poses)
                    .map(|(frame, pose)| json!({"frame":frame,"pose":pose}))
                    .collect(),
            );
        }
    }
    result["review_required"] = json!(!result["blockers"].as_array().unwrap().is_empty());
    Ok(result)
}

fn cuts(keys: &[Value]) -> BTreeSet<u64> {
    keys.windows(2)
        .filter(|pair| pair[0]["curve"] == "cut")
        .filter_map(|pair| pair[1]["frame"].as_u64())
        .collect()
}

fn scalar(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| "Expected a finite number".into())
}

fn blend(a: &Value, b: &Value, t: f64) -> Result<Value, String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            let mut out = serde_json::Map::new();
            for (k, v) in x {
                out.insert(k.clone(), blend(v, &y[k], t)?);
            }
            Ok(Value::Object(out))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .map(|(a, b)| blend(a, b, t))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        (Value::Number(_), Value::Number(_)) => {
            let (x, y) = (scalar(a)?, scalar(b)?);
            if x == y {
                return Ok(a.clone());
            }
            serde_json::Number::from_f64(x * (1.0 - t) + y * t)
                .map(Value::Number)
                .ok_or_else(|| "Channel overflow".into())
        }
        _ => Err("Keyframes must specify matching finite camera and transform channels".into()),
    }
}

enum Curve {
    Linear,
    Smooth,
    Cut,
    Ease(f64, f64),
}
impl Curve {
    fn parse(curve: Option<&Value>, last: bool) -> Result<Self, String> {
        let Some(v) = curve else {
            return Ok(Self::Linear);
        };
        match v.as_str() {
            Some("linear") => Ok(Self::Linear),
            Some("smooth") => Ok(Self::Smooth),
            Some("cut") => Ok(Self::Cut),
            None if !last && fields(v, &["ease"]) => {
                let p = v["ease"]
                    .as_array()
                    .filter(|p| p.len() == 2)
                    .ok_or("Specify outgoing ease as [ease_in,ease_out]")?;
                let (x, y) = (scalar(&p[0])?, scalar(&p[1])?);
                if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                    return Err("Ease controls must be in 0..1".into());
                }
                Ok(Self::Ease(x, y))
            }
            _ => Err("Use linear, smooth, cut or an outgoing ease pair".into()),
        }
    }

    fn weight(&self, t: f64) -> f64 {
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Ease(x, y) if t > 0.0 => motion::ease(t, *x, *y),
            _ => 0.0,
        }
    }
}

fn pose(key: &Value, world: bool) -> Result<Value, String> {
    if !fields(
        key,
        &[
            "frame",
            "azimuth",
            "elevation",
            "lens",
            "nodes",
            "look",
            "pbr",
            "joints",
            "curve",
            "shot",
        ],
    ) {
        return Err("Unsupported keyframe channel".into());
    }
    if key.get("shot").is_some() != world {
        return Err("Specify a world shot on every keyframe or none".into());
    }
    let mut p =
        json!({"azimuth":-58,"elevation":21,"lens":52,"nodes":{},"look":{},"pbr":{},"joints":{}});
    for k in ORBIT.into_iter().chain(CHANNELS) {
        if let Some(v) = key.get(k) {
            if CHANNELS.contains(&k) && !v.is_object() {
                return Err(format!("Expected an object for {k}"));
            }
            p[k] = v.clone();
        }
    }
    if world {
        if !fields(
            &key["shot"],
            &[
                "eye_m",
                "target_m",
                "lens_mm",
                "sensor_mm",
                "focus_m",
                "f_stop",
                "azimuth_deg",
                "elevation_deg",
                "roll_deg",
                "shift_x",
                "shift_y",
            ],
        ) || ORBIT.iter().any(|&k| key.get(k).is_some())
        {
            return Err("World shots require eye_m and target_m without orbit angles".into());
        }
        p["shot"] = key["shot"].clone();
        camera(&p, [[0.0; 3]; 2], 1.0)?;
    } else {
        orbit_angles(&p)?;
    }
    blend(&p, &p, 0.0)?;
    Ok(p)
}

fn sample(video: &Value, samples: Option<&BTreeSet<u64>>) -> Result<Vec<Value>, String> {
    fps(video)?;
    let keys = video["keyframes"]
        .as_array()
        .filter(|keys| keys.len() >= 2)
        .ok_or("Specify at least two video keyframes")?;
    let world = keys[0].get("shot").is_some();
    let mut frames = Vec::new();
    let mut prev: Option<(u64, Value, Curve)> = None;
    for (i, key) in keys.iter().enumerate() {
        let frame = key["frame"]
            .as_u64()
            .filter(|&f| f < LIMIT && (i != 0 || f == 0))
            .ok_or("Use increasing integer frames starting at zero, up to 99999")?;
        let b = pose(key, world)?;
        let outgoing = Curve::parse(key.get("curve"), i + 1 == keys.len())?;
        if let Some((start, a, curve)) = prev {
            if frame <= start {
                return Err("Use strictly increasing frames".into());
            }
            let mut append = |j: u64| -> Result<(), String> {
                let pose = if matches!(curve, Curve::Cut) {
                    a.clone()
                } else {
                    let t = curve.weight((j - start) as f64 / (frame - start) as f64);
                    blend(&a, &b, t)?
                };
                frames.push(pose);
                Ok(())
            };
            if let Some(indices) = samples {
                let mut selected = indices.range(start..frame).peekable();
                if selected.peek().is_none() && !matches!(curve, Curve::Cut) {
                    blend(&a, &b, 0.0)?;
                }
                for &j in selected {
                    append(j)?;
                }
            } else {
                for j in start..frame {
                    append(j)?;
                }
            }
        }
        prev = Some((frame, b, outgoing));
    }
    let (end, last, _) = prev.unwrap();
    if samples.is_none_or(|s| s.contains(&end)) {
        frames.push(last);
    }
    Ok(frames)
}

pub fn timeline(video: &Value) -> Result<Vec<Value>, String> {
    sample(video, None)
}

fn number(v: &Value, key: &str, default: f64) -> Result<f64, String> {
    v.get(key)
        .map_or(Ok(default), scalar)
        .map_err(|_| format!("Expected a finite {key}"))
}

fn xyz(v: &Value) -> Result<DVec3, String> {
    let p = v
        .as_array()
        .filter(|p| p.len() == 3)
        .ok_or("Use finite XYZ triples for eye_m and target_m")?;
    Ok(DVec3::new(scalar(&p[0])?, scalar(&p[1])?, scalar(&p[2])?))
}

fn orbit_angles(p: &Value) -> Result<(f64, f64, f64), String> {
    let azimuth = number(p, "azimuth", -58.)?;
    let elevation = number(p, "elevation", 21.)?;
    let lens = number(p, "lens", 52.)?;
    if elevation.abs() >= 89.99 || lens <= 0. || lens > 5000. {
        return Err("Invalid orbit elevation or focal length".into());
    }
    Ok((azimuth, elevation, lens))
}

fn orbit(p: &Value, bounds: [[f64; 3]; 2], ratio: f64) -> Result<Value, String> {
    let (azimuth, elevation, lens) = orbit_angles(p)?;
    let [low, high] = bounds.map(DVec3::from_array);
    let size = high - low;
    if !size.is_finite() || size.min_element() < 0. {
        return Err("Expected finite ordered scene bounds".into());
    }
    let aim = low + size * 0.5;
    let (sa, ca) = azimuth.to_radians().sin_cos();
    let (se, ce) = elevation.to_radians().sin_cos();
    let forward = -DVec3::new(ca * ce, sa * ce, se);
    let right = forward.cross(DVec3::Z).normalize();
    let up = right.cross(forward);
    // Fit the eight corners at their own depths, retaining an 8% image margin.
    let mut distance = 0.13f64;
    for x in [low.x, high.x] {
        for y in [low.y, high.y] {
            for z in [low.z, high.z] {
                let v = DVec3::new(x, y, z) - aim;
                let half_width = v.dot(right).abs().max(v.dot(up).abs() / ratio);
                distance =
                    distance.max((half_width * lens / (18. * 0.84)).max(0.13) - v.dot(forward));
            }
        }
    }
    let eye = aim - forward * distance;
    if !eye.is_finite() {
        return Err("Camera distance overflow".into());
    }
    Ok(json!({"eye_m":eye.to_array(),"target_m":aim.to_array(),"lens_mm":lens}))
}

/// Normalize one still or timeline pose. The aspect convention is height / width.
pub fn camera(pose: &Value, bounds: [[f64; 3]; 2], ratio: f64) -> Result<Value, String> {
    if !pose.is_object() || !(0.1..=10.).contains(&ratio) {
        return Err("Expected a camera pose and a height ratio in 0.1..10".into());
    }
    let data = match pose.get("shot") {
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err("Expected a shot object".into()),
        None => orbit(pose, bounds, ratio)?,
    };
    let direction = xyz(&data["target_m"])? - xyz(&data["eye_m"])?;
    if !direction.is_finite() || direction.x.hypot(direction.y) < 1e-9 {
        return Err("Camera must have a nonzero horizontal view direction".into());
    }
    let sensor = number(&data, "sensor_mm", 36.)?;
    let lens = number(&data, "lens_mm", 52.)?;
    let height = number(&data, "height_ratio", ratio)?;
    if sensor <= 0. || lens <= 0. || !(0.1..=10.).contains(&height) {
        return Err("Invalid camera parameters".into());
    }
    // Only carry camera channels through, even for a still supplied by a project.
    let mut shot = json!({"eye_m":data["eye_m"],"target_m":data["target_m"],
        "sensor_mm":sensor,"lens_mm":lens,"height_ratio":height,
        "azimuth_deg":number(&data,"azimuth_deg",-120.)?,
        "elevation_deg":number(&data,"elevation_deg",36.)?});
    for key in ["roll_deg", "shift_x", "shift_y"] {
        if let Some(v) = data.get(key) {
            let x = scalar(v)?;
            if key.starts_with("shift_") && x.abs() > 4.0 {
                return Err(format!("{key} must be within four sensor widths"));
            }
            shot[key] = json!(x);
        }
    }
    if let Some(right) = data.get("sun_from_right") {
        shot["sun_from_right"] = json!(right.as_bool().ok_or("Use boolean sun_from_right")?);
    }
    if data.get("focus_m").is_some() || data.get("f_stop").is_some() {
        let focus = scalar(&data["focus_m"])?;
        let aperture = scalar(&data["f_stop"])?;
        if focus <= lens * 0.001 || !(0.5..=128.).contains(&aperture) {
            return Err("Use focus_m beyond the focal length with f_stop in 0.5..128".into());
        }
        shot["focus_m"] = json!(focus);
        shot["f_stop"] = json!(aperture);
    }
    if data.get("shutter_deg").is_some() || data.get("motion_from").is_some() {
        let angle = scalar(&data["shutter_deg"])?;
        let prev = &data["motion_from"];
        if angle <= 0.
            || angle > 360.
            || !prev.is_object()
            || prev.get("motion_from").is_some()
            || prev.get("shutter_deg").is_some()
        {
            return Err("Specify the previous shot and a shutter angle in (0,360]".into());
        }
        shot["shutter_deg"] = json!(angle);
        shot["motion_from"] = camera(&json!({"shot":prev}), bounds, ratio)?;
    }
    Ok(shot)
}

/// Convert a production plan's video section into render-ready, per-frame poses.
pub fn render_timeline(
    video: &Value,
    bounds: [[f64; 3]; 2],
    ratio: f64,
) -> Result<Vec<Value>, String> {
    let mut frames = timeline(video)?;
    let cuts = cuts(video["keyframes"].as_array().unwrap());
    if video["temporal"] == true && !cuts.is_empty() {
        return Err("Apply temporal filtering separately to each continuous shot".into());
    }
    let world = frames[0].get("shot").is_some();
    let mut sun = None;
    for (i, p) in frames.iter_mut().enumerate() {
        let shot = camera(p, bounds, ratio).map_err(|e| format!("Frame {i}: {e}"))?;
        let angles = (shot["azimuth_deg"].as_f64(), shot["elevation_deg"].as_f64());
        if sun.is_some_and(|prev| prev != angles) {
            return Err("Use a fixed sun direction for a world sequence".into());
        }
        sun = Some(angles);
        p["shot"] = shot;
    }
    if let Some(v) = video.get("shutter_deg") {
        let angle = scalar(v)?;
        if !world || angle <= 0. || angle > 360. {
            return Err("Camera shutter requires world shots and an angle in (0,360]".into());
        }
        // Attach from back to front so a previous pose never includes its own history.
        for i in (1..frames.len()).rev() {
            if !cuts.contains(&(i as u64)) {
                frames[i]["shot"]["shutter_deg"] = json!(angle);
                frames[i]["shot"]["motion_from"] = frames[i - 1]["shot"].clone();
            }
        }
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_time_and_revision_scope() {
        let original = json!({"fps":24,"beats":[{"end_s":1.25,"visual":"折起","hit_s":0.5},
            {"end_frame":48,"visual":"停住","hit_s":1.5,"read_s":0.75}]});
        let mut edited = original.clone();
        edited["beats"][1]["sound"] = json!("轻响");
        let out = plan_beats(&edited, Some(&original), None).unwrap();
        assert_eq!(out["blockers"][0]["missing_frames"], 6);
        assert_eq!(out["review_required"], true);
        assert_eq!(out["delivery_allowed"], false);
        assert_eq!(out["changes"]["scope"], "sound");
        assert_eq!(out["changes"]["preview"][0], 29);
        edited["silent"] = json!(true);
        assert!(plan_beats(&edited, None, None).is_err());
        assert_eq!(frames(&json!(1.5), 25, false).unwrap(), 38);
        assert_eq!(frames(&json!(0.14), 100, true).unwrap(), 14);
        assert_eq!(frames(&json!(0.145), 100, false).unwrap(), 15);
    }

    #[test]
    fn sparse_studies_match_render_frames_at_hits_and_cuts() {
        let beats = json!({"fps":24,"beats":[{"end_frame":48,"visual":"run","hit_s":0.5}]});
        let mut plan = json!({"video":{"fps":24,"keyframes":[
            {"frame":0,"azimuth":10,"curve":"smooth"},
            {"frame":19,"azimuth":50,"curve":"cut"},
            {"frame":25,"azimuth":0},{"frame":47,"azimuth":-60}]}});
        let out = plan_beats(&beats, None, Some(&plan)).unwrap();
        let all = timeline(&plan["video"]).unwrap();
        assert_eq!(out["preview"], json!([0, 11, 12, 13, 24, 25, 47]));
        for study in out["studies"].as_array().unwrap() {
            assert_eq!(
                study["pose"],
                all[study["frame"].as_u64().unwrap() as usize]
            );
        }
        plan["video"]["fps"] = json!(25);
        let mismatch = plan_beats(&beats, None, Some(&plan)).unwrap();
        assert_eq!(mismatch["blockers"][0]["issue"], "video_timing");
        assert!(mismatch.get("studies").is_none());
    }

    #[test]
    fn animation_channels_and_outgoing_curve() {
        let mut video = json!({"fps":24,"keyframes":[
            {"frame":0,"azimuth":0,"curve":"smooth","nodes":{"a":{"offset_m":[0,0,0]}},
             "pbr":{"a":{"roughness":0}},"look":{"exposure":-1}},
            {"frame":4,"azimuth":100,"nodes":{"a":{"offset_m":[4,0,0]}},
             "pbr":{"a":{"roughness":1}},"look":{"exposure":1}}]});
        let p = timeline(&video).unwrap();
        assert_eq!(p[1]["azimuth"], 15.625);
        assert_eq!(p[2]["nodes"]["a"]["offset_m"][0], 2.0);
        assert_eq!(p[2]["pbr"]["a"]["roughness"], 0.5);
        assert_eq!(p[2]["look"]["exposure"], 0.0);
        video["keyframes"][0]["curve"] = json!({"ease":[0.9,0.1]});
        assert!(timeline(&video).unwrap()[2]["azimuth"].as_f64().unwrap() < 50.);
        video["keyframes"][0]["curve"]["ease"][1] = json!(1.2);
        assert!(timeline(&video).is_err());
        video["keyframes"][0]["curve"] = json!("linear");
        video["keyframes"][0]["nodes"] = json!({});
        assert!(timeline(&video).is_err());
    }

    #[test]
    fn dolly_rack_focus_roll_and_shutter_boundary() {
        let mut video = json!({"fps":24,"shutter_deg":165,"keyframes":[
            {"frame":0,"shot":{"eye_m":[0,-4,1],"target_m":[0,0,1],"lens_mm":45,
             "focus_m":4,"f_stop":2.8,"roll_deg":0}},
            {"frame":4,"shot":{"eye_m":[1,-2,1],"target_m":[0,0,1],"lens_mm":45,
             "focus_m":2,"f_stop":2.8,"roll_deg":180}}]});
        let render = |v: &Value| render_timeline(v, [[0.; 3]; 2], 0.625);
        let p = render(&video).unwrap();
        assert_eq!(p[2]["shot"]["eye_m"], json!([0.5, -3.0, 1]));
        assert_eq!(p[2]["shot"]["focus_m"], 3.0);
        assert_eq!(p[2]["shot"]["roll_deg"], 90.0);
        assert_eq!(p[2]["shot"]["motion_from"]["roll_deg"], 45.0);
        for frame in &p {
            assert_eq!(camera(frame, [[0.; 3]; 2], 0.625).unwrap(), frame["shot"]);
            assert!(frame["shot"]["motion_from"].get("motion_from").is_none());
        }
        video["keyframes"][0]["curve"] = json!("cut");
        let p = render(&video).unwrap();
        assert!(p[4]["shot"].get("motion_from").is_none());
        video["keyframes"][0]["shot"]["focus_m"] = json!(0.01);
        assert!(render(&video).is_err());
    }

    #[test]
    fn orbit_fits_bounds_and_rejects_vertical_view() {
        let bounds = [[-1., -2., -3.], [1., 2., 3.]];
        let shot = camera(&json!({"azimuth":0,"elevation":0,"lens":36}), bounds, 0.5).unwrap();
        let eye = xyz(&shot["eye_m"]).unwrap();
        assert!((eye.x - (1. + 6. * 36. / (18. * 0.84))).abs() < 1e-10);
        assert_eq!(eye.y, 0.);
        assert!(camera(
            &json!({"shot":{"eye_m":[0,0,4],"target_m":[0,0,0]}}),
            bounds,
            0.5
        )
        .is_err());
        assert!(camera(&json!({"elevation":90}), bounds, 0.5).is_err());
    }
}
