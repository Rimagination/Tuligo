//! Aggregate only observed samples. An unsupported clock or a missing stage is not zero.
use super::*;

pub(super) fn parse_profile(v: &Value) -> Result<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    if v["version"] != 1 {
        return Err("Unknown GPU profile version".into());
    }
    if let Some(cpu) = v.get("cpu") {
        let times = cpu["stages_s"].as_object().ok_or("Invalid CPU profile")?;
        if times.values().any(|t| {
            !t.as_f64()
                .is_some_and(|s| s >= 0. && (s * 1000.).is_finite())
        }) {
            return Err("Invalid CPU duration".into());
        }
    }
    let g = &v["gpu"];
    if let Some(s) = g["stages_s"].as_object() {
        if s.values().chain([&g["sum_s"], &g["span_s"]]).any(|x| {
            !x.as_f64()
                .is_some_and(|t| t >= 0. && (t * 1000.).is_finite())
        }) {
            return Err("Invalid Vulkan duration".into());
        }
    }
    if let Some(b) = v.get("bytes") {
        for k in ["local", "nonlocal"] {
            let h = &b[k];
            let peak = h["peak"].as_u64().ok_or("Missing heap peak")?;
            if ["start", "end"]
                .iter()
                .any(|&key| !h[key].as_u64().is_some_and(|n| n <= peak))
            {
                return Err("Inconsistent heap peak".into());
            }
        }
    }
    Ok(v.clone())
}
pub(super) fn summary(frames: &[&Frame]) -> Value {
    let rows = frames.iter().copied().filter(|f| f.profile.is_object());
    if rows.clone().next().is_none() {
        return Value::Null;
    }
    let mut stages = BTreeMap::<&str, Vec<f64>>::new();
    let mut first = BTreeMap::<&str, Vec<f64>>::new();
    let mut curve = Vec::new();
    let mut cpu = BTreeMap::<&str, Vec<f64>>::new();
    let mut lost = 0u64;
    let mut submissions = 0u64;
    for f in rows.clone() {
        if f.warm() {
            if let Some(parts) = f.profile["cpu"]["stages_s"].as_object() {
                for (key, t) in parts {
                    if let Some(x) = t.as_f64() {
                        cpu.entry(key).or_default().push(x);
                    }
                }
            }
        }
        let g = &f.profile["gpu"];
        lost = lost.saturating_add(g["lost"].as_u64().unwrap_or(0));
        submissions = submissions.saturating_add(g["submissions"].as_u64().unwrap_or(0));
        if let Some(t) = g["stages_s"].as_object() {
            for (k, s) in t {
                if let Some(x) = s.as_f64() {
                    if f.index == 0 {
                        first.entry(k).or_default().push(x);
                    } else if f.warm() {
                        stages.entry(k).or_default().push(x);
                    }
                }
            }
        }
        let m = &f.profile["bytes"]["local"];
        if m["peak"].is_u64() {
            curve.push(json!({"round":f.round,"frame":f.index,"peak":m["peak"],"end":m["end"]}));
        }
    }
    let mut cpu_times = json!({});
    for (k, v) in cpu {
        cpu_times[k] = timing(v.into_iter());
    }
    let mut times = json!({});
    for (k, v) in stages {
        times[k]["resident"] = timing(v.into_iter());
    }
    for (k, v) in first {
        times[k]["first"] = timing(v.into_iter());
    }
    let peak = rows
        .clone()
        .filter(|f| f.profile["bytes"]["local"]["peak"].is_u64())
        .max_by_key(|f| f.profile["bytes"]["local"]["peak"].as_u64());
    let warm = rows.clone().filter(|f| f.warm());
    json!({"frames":rows.clone().count(),"submissions":submissions,"lost":lost,
        "unavailable":rows.clone().filter(|f|f.profile["gpu_unavailable"]==true).count(),
        "cpu_stages":cpu_times,"workspace_peak_bytes":rows.clone().filter_map(|f|f.profile["cpu"]["workspace_bytes"].as_u64()).max(),
        "stages":times,"sum":timing(warm.clone().filter_map(|f|f.profile["gpu"]["sum_s"].as_f64())),
        "span":timing(warm.filter_map(|f|f.profile["gpu"]["span_s"].as_f64())),
        "local_peak_bytes":peak.map(|f|&f.profile["bytes"]["local"]["peak"]),
        "at_peak_bytes":peak.map(|f|&f.profile["bytes"]["local"]["at_peak"]),
        "nonlocal_peak_bytes":rows.clone().filter_map(|f|f.profile["bytes"]["nonlocal"]["peak"].as_u64()).max(),
        "driver_max_sample_bytes":rows.clone().filter_map(|f|f.profile["driver_sample_bytes"]["usage"].as_u64()).max(),
        "reset_max_live":rows.clone().filter_map(|f|f.profile["after_reset_live"].as_u64()).max(),
        "curve_bytes":curve})
}
