//! Finite analytic ship wakes for an authored, straight course. Coordinates
//! are in world metres, independent of frame order and camera position.
use glam::{Vec2, Vec3};
use serde_json::Value;

pub struct Wake {
    origin: Vec2,
    velocity: Vec2,
    axis: Vec2,
    half_length: f32,
    half_beam: f32,
    height: f32,
    k: f32,
}

impl Wake {
    pub fn read(art: &Value) -> Vec<Self> {
        let Some(items) = art["boat_wakes"].as_array() else {
            return Vec::new();
        };
        items
            .iter()
            .map(|v| {
                let pair = |key: &str| {
                    Vec2::from_array(crate::model::array(&v[key], [0., 0.]).map(|x| x as f32))
                };
                let velocity = pair("velocity_m_s");
                let scalar = |key: &str| v[key].as_f64().unwrap() as f32;
                let w = Self {
                    origin: pair("origin_m"),
                    velocity,
                    axis: velocity.normalize(),
                    half_length: 0.5 * scalar("length_m"),
                    half_beam: 0.5 * scalar("beam_m"),
                    height: scalar("height_m"),
                    k: (9.81 / velocity.length_squared()).clamp(0.48, 3.8),
                };
                assert!(
                    w.origin.is_finite()
                        && w.axis.is_finite()
                        && w.half_length > 0.
                        && w.half_beam > 0.
                        && w.height > 0.,
                    "Invalid boat wake"
                );
                w
            })
            .collect()
    }

    // The foam mesh is drawn at the waterline at t=0. It translates with
    // the emitter and rises through the crests as the wash breaks up.
    pub fn foam(&self, p: Vec3, t: f32) -> Vec3 {
        let phase = 2.73 * p.x + 1.62 * p.y;
        let drift = 0.075 * ((phase + t * 2.5).sin() - phase.sin());
        let mut q = p + (self.velocity * t + self.axis.perp() * drift).extend(0.);
        q.z += 0.052 * (t * 5.3 + phase).sin();
        q
    }

    fn elevation(&self, xy: Vec2, time: f32) -> Option<f32> {
        let p = xy - (self.origin + self.velocity * time);
        let down = self.half_length - p.dot(self.axis);
        let reach = self.half_length * 2. + 36.;
        if down < -2. || down > reach {
            return None;
        }
        let side = p.dot(self.axis.perp()).abs();
        if side > self.half_beam + 0.36 * down + 10. {
            return None;
        }
        let d = down.max(0.);
        let stern = d - 2. * self.half_length;
        let bow_edge = self.half_beam * (1. - (-d * 0.82).exp());
        let outside = side - bow_edge - 0.32 * d;
        let ridge = (-(outside / (1. + 0.072 * d)).powi(2)).exp();
        let bow = ridge * (outside * self.k * 1.83).cos() * (-0.041 * d).exp();
        let wash = if stern > 0. {
            let r = side / (self.half_beam + 0.22 * stern);
            (-r * r - 0.081 * stern).exp() * (self.k * stern + 0.48 * r * r).sin()
        } else {
            0.
        };
        let fade = (1. + 0.5 * down.min(0.)).powi(2) * ((reach - d) * 0.12).min(1.);
        Some(self.height * fade * (bow + 0.78 * wash))
    }

    pub fn apply(&self, v: &mut Vec3, n: &mut Vec3, time: f32) {
        let xy = v.truncate();
        let Some(dz) = self.elevation(xy, time) else {
            return;
        };
        v.z += dz;
        let slope = |a| {
            (self.elevation(xy + a, time).unwrap_or(0.)
                - self.elevation(xy - a, time).unwrap_or(0.))
                / 0.16
        };
        *n = (*n / n.z - Vec3::new(slope(Vec2::X * 0.08), slope(Vec2::Y * 0.08), 0.)).normalize();
    }
}

#[test]
fn wake_moves_with_emitter_without_changing_far_water() {
    let waves = Wake::read(&serde_json::json!({"boat_wakes":[{
        "origin_m":[1,0],"velocity_m_s":[3,0],"beam_m":4,"length_m":20,"height_m":0.24
    }]}));
    let w = &waves[0];
    let shift = Vec2::new(6., 0.);
    let p = Vec2::new(9., 2.);
    assert_eq!(w.elevation(p, 0.), w.elevation(p + shift, 2.));
    assert!(w.elevation(p, 0.).unwrap() > 0.1);
    assert_eq!(w.elevation(Vec2::splat(250.), 1.), None);
    let mut v = p.extend(-1.);
    let mut n = Vec3::Z;
    w.apply(&mut v, &mut n, 0.);
    assert!(v.z > -0.9 && n.is_normalized());
    assert_eq!(w.foam(p.extend(0.), 0.).truncate(), p);
}
