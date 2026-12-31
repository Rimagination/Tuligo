use super::*;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) struct Strike {
    pub frame: f64,
    pub x: f64,
}

pub(super) fn schedule(v: &Value, fps: usize, frames: usize, scale: f64) -> Result<Vec<Strike>> {
    let last = (frames - 1) as f64;
    let speed = v.get("speed_mps").is_some();
    let step = v.get("step_m").is_some();
    let cadence = v.get("cadence_spm").is_some();
    if let Some(rows) = v.get("strikes") {
        if speed || step || cadence {
            return Err("Use explicit strikes or automatic pace parameters".into());
        }
        let rows = rows
            .as_array()
            .filter(|a| (4..=100_004).contains(&a.len()))
            .ok_or("Supply at least four [frame, x_m] contacts")?;
        let mut events = Vec::with_capacity(rows.len());
        for row in rows {
            let [frame, x] = vector(row, "[frame, x_m]")?;
            events.push(Strike { frame, x });
        }
        if events[1].frame > 0.
            || events[events.len() - 2].frame <= last
            || events
                .windows(2)
                .any(|w| w[1].frame - w[0].frame < 1e-6 || w[1].x <= w[0].x)
        {
            return Err("Use strictly increasing strike times and X positions, with contacts bracketing the shot".into());
        }
        return Ok(events);
    }
    let velocity = number(v, "speed_mps", 1.2, 0.05, 3.)?;
    let default_step = 0.62 * scale * (velocity / 1.2).sqrt();
    let rate = number(v, "cadence_spm", 60. * 1.2 / (0.62 * scale), 12., 240.)?;
    let length = number(
        v,
        "step_m",
        if speed && cadence {
            60. * velocity / rate
        } else {
            default_step
        },
        0.03,
        1.25,
    )?;
    let rate = if speed && !cadence {
        60. * velocity / length
    } else {
        rate
    };
    if !(12.0..=240.).contains(&rate) || !(0.05..=3.).contains(&(length * rate / 60.)) {
        return Err("Pace requires cadence 12..240 spm and speed 0.05..3 m/s".into());
    }
    if speed && step && cadence && (rate * length / 60. - velocity).abs() > 1e-6 {
        return Err("speed_mps must agree with step_m * cadence_spm / 60".into());
    }
    let interval = 60. * fps as f64 / rate;
    let count = (last / interval).floor() as i64;
    Ok((-2..=count + 4)
        .map(|i| Strike {
            frame: i as f64 * interval,
            x: i as f64 * length,
        })
        .collect())
}

fn ease(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) struct Support {
    pub pelvis: V,
    pub phase: f64,
    pub feet: [Foot; 2],
}

pub(super) fn sample(g: &Gait, t: f64) -> Result<Support> {
    let e = &g.strikes;
    let after = e.partition_point(|s| s.frame <= t);
    if after < 2 || after + 1 >= e.len() {
        return Err("No bracketing strike pair at sample time".into());
    }
    let i = after - 1;
    let (a, b) = (e[i], e[i + 1]);
    let dt = b.frame - a.frame;
    let u = (t - a.frame) / dt;
    let s = if i % 2 == 0 { -1. } else { 1. };
    let z = g.ankle_height + g.thigh + g.shin;
    // Cubic Hermite interpolation gives the same travel velocity on both
    // sides of an uneven heel strike. Width oscillates about the centre line.
    let pelvis = if g.transfer {
        let center = |k: usize| e[k].x - 0.445 * (e.get(k + 1).unwrap_or(&e[k]).x - e[k].x);
        let slope = |k: usize| (center(k + 1) - center(k - 1)) / (e[k + 1].frame - e[k - 1].frame);
        let travel = center(i)
            + (center(i + 1) - center(i)) * ease(u)
            + dt * u * (1. - u) * ((1. - u) * slope(i) - u * slope(i + 1));
        V::new(
            travel + 0.0055 * (TAU * u).sin(),
            s * 0.033 * (PI * (u + 0.043)).sin(),
            z - 0.048 + 0.037 * (PI * (u - 0.085)).sin().powi(2),
        )
    } else {
        let front = (1. - u) * (b.x - a.x) + u * (e[i + 2].x - b.x);
        V::new(
            a.x + (b.x - a.x) * u - 0.44 * front - 0.008 * (TAU * u).sin(),
            s * 0.023 * (PI * u).sin(),
            z - 0.043 + 0.017 * (PI * u).sin().powi(2) + 0.013 * (TAU * u).cos().max(0.).powi(4),
        )
    };
    let feet = if i % 2 == 0 {
        [foot(g, i, t), foot(g, i - 1, t)]
    } else {
        [foot(g, i - 1, t), foot(g, i, t)]
    };
    Ok(Support {
        pelvis: pelvis + g.origin,
        feet,
        phase: PI * ((i % 2) as f64 + u),
    })
}

// The lower convex envelope rolls without sliding. At a change of contact,
// the ground anchor advances by the length of the intervening sole segment.
// This is also exact for a flat heel-to-toe profile.
struct Vertex {
    x: f64,
    z: f64,
    angle: f64,
    anchor: f64,
}
pub(super) struct Sole {
    hull: Vec<Vertex>,
}
impl Sole {
    pub(super) fn parse(v: &Value) -> Result<Self> {
        let mut points = if let Some(values) = v.get("sole_profile") {
            if v.get("heel").is_some() || v.get("toe").is_some() {
                return Err("Use sole_profile or heel and toe".into());
            }
            values
                .as_array()
                .filter(|v| (2..=2048).contains(&v.len()))
                .ok_or("Supply 2..2048 sole [x,z] points")?
                .iter()
                .map(|p| vector(p, "sole [x,z]"))
                .collect::<Result<Vec<[f64; 2]>>>()?
        } else {
            vec![
                [number(v, "heel", -0.082, -0.5, -0.001)?, 0.],
                [number(v, "toe", 0.213, 0.001, 0.55)?, 0.],
            ]
        };
        if points
            .iter()
            .any(|[x, z]| x.abs() > 0.55 || !(0.0..=0.3).contains(z))
            || !points.iter().any(|p| p[1] == 0.)
        {
            return Err(
                "Sole points require |x| <= 0.55 m, z in 0..0.3 m and a ground point at z=0".into(),
            );
        }
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        points.dedup_by(|a, b| a[0] == b[0]);
        if points[0][0] >= 0. || points.last().unwrap()[0] <= 0. {
            return Err("Sole must span heel and toe".into());
        }
        let mut hull: Vec<Vertex> = vec![];
        for [x, z] in points {
            while hull.len() >= 2 {
                let b = &hull[hull.len() - 1];
                let a = &hull[hull.len() - 2];
                if (b.x - a.x) * (z - b.z) > (b.z - a.z) * (x - b.x) {
                    break;
                }
                hull.pop();
            }
            let (angle, anchor) = hull.last().map_or((-PI, 0.), |v| {
                let (dx, dz) = (x - v.x, z - v.z);
                (dz.atan2(dx), v.anchor + dx.hypot(dz))
            });
            hull.push(Vertex {
                x,
                z,
                angle,
                anchor,
            });
        }
        let flat = &hull[hull.partition_point(|v| v.angle <= 0.) - 1];
        let shift = flat.x - flat.anchor;
        for v in &mut hull {
            v.anchor += shift;
        }
        Ok(Self { hull })
    }
}

pub(super) struct Foot {
    pub phase: f64,
    pub planted: bool,
    pub ankle: V,
    pub rotation: DQuat,
    pub contact_local: V,
    pub anchor: V,
    origin: V,
    heel: V,
    toe: V,
    pitch: f64,
    yaw: f64,
}

impl Foot {
    pub(super) fn description(&self) -> Value {
        json!({"phase":self.phase,"planted":self.planted,"pitch_deg":self.pitch,"yaw_deg":self.yaw,
            "shoe_origin_m":self.origin.to_array(),"heel_m":self.heel.to_array(),"toe_m":self.toe.to_array(),
            "contact_m":(self.ankle+self.rotation*self.contact_local).to_array()})
    }
}

fn foot(g: &Gait, j: usize, t: f64) -> Foot {
    let s = if j % 2 == 0 { -1. } else { 1. };
    let (a, b) = (g.strikes[j], g.strikes[j + 2]);
    let p = (t - a.frame) / (b.frame - a.frame);
    let planted = p <= g.stance;
    let u = ((p - g.stance) / (1. - g.stance)).clamp(0., 1.);
    let wave = (PI * u).sin().powi(2);
    let (pitch, reach, lift) = if g.transfer {
        let angle = if planted {
            -11. * (1. - ease(p / 0.102)) + 36. * ease((p - 0.415) / (g.stance - 0.415))
        } else {
            36. + 9. * ease(u / 0.145)
                - 45. * ease((u - 0.145) / 0.465)
                - 11. * ease((u - 0.61) / 0.31)
        };
        (
            angle,
            ease(u) - 0.64 * (u * (1. - u)).powi(2),
            (0.023 + 0.012 * (PI * u).cos()) * wave,
        )
    } else {
        let angle = if planted {
            -14. * (1. - ease(p / 0.094)) + 34. * ease((p - 0.39) / (g.stance - 0.39))
        } else {
            34. + 7. * ease(u / 0.138)
                - 41. * ease((u - 0.138) / 0.435)
                - 14. * ease((u - 0.573) / 0.38)
        };
        (angle, ease(u), 0.036 * wave)
    };
    let roll = pitch.to_radians();
    let yaw = s * (4.4 + 1.9 * wave);
    let heading = DQuat::from_rotation_z(yaw.to_radians());
    let rotation = heading * DQuat::from_rotation_y(roll);
    let hull = &g.sole.hull;
    let point = &hull[hull.partition_point(|v| v.angle <= roll) - 1];
    let offset = |pt: &Vertex| V::new(pt.x, 0., pt.z);
    let moving_contact = g.origin
        + V::new(
            a.x + (b.x - a.x) * reach,
            s * (0.5 * g.width + 0.019 * wave),
            0.,
        )
        + heading * V::X * point.anchor;
    let origin = moving_contact - rotation * offset(point) + V::Z * lift;
    // An independent strike reference for the slip test. Never derive this
    // from the sampled reach or swing yaw, which could mask contact drift.
    let anchor = g.origin
        + V::new(a.x, s * 0.5 * g.width, 0.)
        + DQuat::from_rotation_z((s * 4.4).to_radians()) * V::X * point.anchor;
    let joint = V::new(ANKLE_X, 0., g.ankle_height);
    Foot {
        phase: p,
        planted,
        origin,
        pitch,
        yaw,
        rotation,
        anchor,
        ankle: origin + rotation * joint,
        contact_local: offset(point) - joint,
        heel: origin + rotation * offset(&hull[0]),
        toe: origin + rotation * offset(hull.last().unwrap()),
    }
}
