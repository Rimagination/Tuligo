//! Contact-driven biped in metres, Z up, moving along +X. Bones are absolute
//! transforms. Skinning uses world_pose * inverse(world_rest).
mod contacts;
mod skeleton;
#[cfg(test)]
mod tests;

use super::{error, load, Options, Result};
use contacts::{Foot, Sole, Strike};
use glam::{DMat4, DQuat, DVec3 as V};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufWriter, Write},
};

type Bones = BTreeMap<String, DMat4>;
pub(super) struct Walk {
    pub rest: Bones,
    pub poses: Vec<Bones>,
    pub report: Value,
}

const SIDES: [&str; 2] = ["L", "R"];
const ANKLE_X: f64 = -0.007;

struct Gait {
    strikes: Vec<Strike>,
    origin: V,
    width: f64,
    shin: f64,
    thigh: f64,
    ankle_height: f64,
    stance: f64,
    transfer: bool,
    sole: Sole,
    swing: f64,
}

fn number(v: &Value, key: &str, default: f64, min: f64, max: f64) -> Result<f64> {
    v.get(key)
        .map_or(Some(default), Value::as_f64)
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("Use finite {key} in {min}..{max}"))
}
fn vector<const N: usize>(v: &Value, name: &str) -> Result<[f64; N]> {
    let values = v
        .as_array()
        .filter(|v| v.len() == N)
        .ok_or_else(|| format!("Expected {name} of length {N}"))?;
    let mut out = [0.; N];
    for (dst, src) in out.iter_mut().zip(values) {
        *dst = src
            .as_f64()
            .filter(|x| x.abs() <= 1e7)
            .ok_or_else(|| format!("Expected finite {name} coordinates within ±1e7"))?;
    }
    Ok(out)
}

impl Gait {
    fn parse(v: &Value, fps: usize, frames: usize) -> Result<Self> {
        if !(1..=120).contains(&fps) || !(1..=100_000).contains(&frames) {
            return Err("Expected fps 1..120 and frames 1..100000".into());
        }
        for k in v.as_object().ok_or("Expected a gait object")?.keys() {
            if !matches!(
                k.as_str(),
                "speed_mps"
                    | "step_m"
                    | "cadence_spm"
                    | "strikes"
                    | "stance"
                    | "width"
                    | "shin"
                    | "thigh"
                    | "ankle_height"
                    | "weight_transfer"
                    | "heel"
                    | "toe"
                    | "sole_profile"
                    | "origin_m"
                    | "arm_swing_deg"
            ) {
                return Err(format!("Unknown gait parameter {k}"));
            }
        }
        let origin = if let Some(p) = v.get("origin_m") {
            V::from_array(vector(p, "origin_m")?)
        } else {
            V::ZERO
        };
        let stance = number(v, "stance", 0.603, 0.52, 0.7)?;
        if !(stance > 0.52 && stance < 0.7) {
            return Err("Use 0.52 < stance < 0.7".into());
        }
        let transfer = v
            .get("weight_transfer")
            .map_or(Some(true), Value::as_bool)
            .ok_or("Use boolean weight_transfer")?;
        let shin = number(v, "shin", 0.441, 0.12, 1.)?;
        let thigh = number(v, "thigh", 0.458, 0.12, 1.)?;
        let strikes = contacts::schedule(v, fps, frames, (shin + thigh) / 0.899)?;
        let avg_step = (strikes.last().unwrap().x - strikes[0].x) / (strikes.len() - 1) as f64;
        Ok(Self {
            origin,
            stance,
            transfer,
            shin,
            thigh,
            strikes,
            width: number(v, "width", 0.18, 0.035, 0.55)?,
            ankle_height: number(v, "ankle_height", 0.109, 0.025, 0.28)?,
            sole: Sole::parse(v)?,
            swing: number(
                v,
                "arm_swing_deg",
                (16. * avg_step / 0.62).clamp(5., 24.),
                0.,
                48.,
            )?
            .to_radians(),
        })
    }
}

#[derive(Default)]
struct Metrics {
    planted: [usize; 2],
    dual: usize,
    penetration: f64,
    gap: f64,
    slip: f64,
    length_error: f64,
    clearance: f64,
    max_drop: f64,
}

impl Metrics {
    fn check(&mut self, g: &Gait, bones: &Bones, feet: &[Foot; 2]) -> Result<()> {
        if !bones.values().all(|b| b.is_finite()) {
            return Err("Non-finite joint matrix".into());
        }
        if feet.iter().all(|f| f.planted) {
            self.dual += 1;
        }
        if !feet.iter().any(|f| f.planted) {
            return Err("Both feet are airborne. Adjust strike spacing or stance".into());
        }
        for (index, s) in SIDES.iter().enumerate() {
            let f = &feet[index];
            let hip = bones[&format!("thigh.{s}")].w_axis.truncate();
            let knee = bones[&format!("shin.{s}")].w_axis.truncate();
            let shoe = bones[&format!("foot.{s}")];
            let ankle = shoe.w_axis.truncate();
            self.length_error = self
                .length_error
                .max((hip.distance(knee) - g.thigh).abs())
                .max((ankle.distance(knee) - g.shin).abs());
            // Measure the actual transformed sole, independently of the
            // requested origin. The contact anchor changes as the shoe rolls.
            let contact = shoe.transform_point3(f.contact_local);
            let height = contact.z - g.origin.z;
            self.penetration = self.penetration.max(-height);
            self.clearance = self.clearance.max(height);
            if f.planted {
                self.planted[index] += 1;
                self.gap = self.gap.max(height.abs());
                self.slip = self
                    .slip
                    .max(contact.truncate().distance(f.anchor.truncate()));
            }
        }
        if self
            .length_error
            .max(self.gap)
            .max(self.slip)
            .max(self.penetration)
            > 1e-6
        {
            return Err("Leg length or foot contact drifted beyond 1 micrometre".into());
        }
        Ok(())
    }
}

fn compute(
    config: &Value,
    fps: usize,
    frames: usize,
    mut observe: impl FnMut([Foot; 2]),
) -> Result<Walk> {
    let g = Gait::parse(config, fps, frames)?;
    let rest = skeleton::rest(&g);
    let mut poses = Vec::with_capacity(frames);
    let mut support = Vec::with_capacity(frames);
    let mut m = Metrics::default();
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for i in 0..frames {
        let (pose, feet, drop) =
            skeleton::frame(&g, &rest, i as f64).map_err(|e| format!("Frame {i}: {e}"))?;
        m.max_drop = m.max_drop.max(drop);
        m.check(&g, &pose, &feet)
            .map_err(|e| format!("Frame {i}: {e}"))?;
        let h = pose["pelvis"].w_axis.z;
        low = low.min(h);
        high = high.max(h);
        poses.push(pose);
        support.push((feet[0].planted as u8) | ((feet[1].planted as u8) << 1));
        observe(feet);
    }
    let strikes: Vec<_> = g.strikes.iter().map(|s| [s.frame, s.x]).collect();
    let first = g.strikes[0];
    let last = *g.strikes.last().unwrap();
    let duration = (last.frame - first.frame) / fps as f64;
    let steps = (strikes.len() - 1) as f64;
    let report = json!({
        "schema":1,"frames":frames,"fps":fps,"bones":rest.len(),"origin_m":g.origin.to_array(),
        "step_m":(last.x-first.x)/steps,"cadence_spm":60.*steps/duration,
        "speed_mps":(last.x-first.x)/duration,"strikes":strikes,"stance":g.stance,
        "weight_transfer":g.transfer,"arm_swing_deg":g.swing.to_degrees(),
        "planted_frames":{"L":m.planted[0],"R":m.planted[1]},"double_support_frames":m.dual,
        "support_mask":support,
        "max_leg_length_error_m":m.length_error,"max_slip_m":m.slip,"max_penetration_m":m.penetration,
        "max_planted_gap_m":m.gap,"max_clearance_m":m.clearance,"max_ik_drop_m":m.max_drop,
        "pelvis_z_range_m":[low,high],"contact_checked":true,"delivery_allowed":false
    });
    Ok(Walk {
        rest,
        poses,
        report,
    })
}

pub(super) fn solve(config: &Value, fps: usize, frames: usize) -> Result<Walk> {
    compute(config, fps, frames, |_| {})
}

fn matrices(bones: &Bones) -> BTreeMap<&str, [f64; 16]> {
    bones
        .iter()
        .map(|(k, m)| (k.as_str(), m.to_cols_array()))
        .collect()
}

pub(super) fn run(opt: &Options) -> Result<Value> {
    let plan = load(&opt.paths[0])?;
    let plan = if let Some(video) = plan.get("video") {
        let frames = super::direction::timeline(video)?.len();
        json!({"fps":video["fps"],"frames":frames,"gait":video["gait"]})
    } else {
        plan
    };
    for key in plan.as_object().ok_or("Expected a gait plan")?.keys() {
        if !matches!(key.as_str(), "gait" | "fps" | "frames") {
            return Err(format!("Unknown gait plan field {key}"));
        }
    }
    let fps = plan["fps"].as_u64().ok_or("Supply integer fps")? as usize;
    let frames = plan["frames"].as_u64().ok_or("Supply integer frames")? as usize;
    let mut contacts = vec![];
    let walk = compute(&plan["gait"], fps, frames, |f| contacts.push(f))?;
    let path = &opt.paths[1];
    let file = BufWriter::new(fs::File::create_new(path).map_err(|e| format!("{path}: {e}"))?);
    write_animation(file, &walk, &contacts)?;
    let mut report = walk.report;
    report["path"] = json!(path);
    Ok(report)
}

fn write_animation(mut file: impl Write, walk: &Walk, contacts: &[[Foot; 2]]) -> Result<()> {
    // Stream matrices one frame at a time instead of creating a second full
    // animation as a tree of JSON numbers.
    write!(file, r#"{{"schema":1,"matrix_order":"column-major","space":"world_m_z_up","fps":{},"frames":{},"rest":"#,
        walk.report["fps"],walk.poses.len()).map_err(error)?;
    serde_json::to_writer(&mut file, &matrices(&walk.rest)).map_err(error)?;
    file.write_all(b",\"report\":").map_err(error)?;
    serde_json::to_writer(&mut file, &walk.report).map_err(error)?;
    file.write_all(b",\"poses\":[").map_err(error)?;
    for (i, pose) in walk.poses.iter().enumerate() {
        if i > 0 {
            file.write_all(b",").map_err(error)?;
        }
        serde_json::to_writer(&mut file, &matrices(pose)).map_err(error)?;
    }
    file.write_all(b"],\"contacts\":[").map_err(error)?;
    for (i, feet) in contacts.iter().enumerate() {
        if i > 0 {
            file.write_all(b",").map_err(error)?;
        }
        let row = json!({"frame":i,"L":feet[0].description(),"R":feet[1].description()});
        serde_json::to_writer(&mut file, &row).map_err(error)?;
    }
    file.write_all(b"]}").map_err(error)?;
    file.flush().map_err(error)
}
