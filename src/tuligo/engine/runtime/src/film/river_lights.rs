//! Analytic direct specular for local lights over open water.
//! Evaluate at the primary depth hit in world coordinates, before lens and tone
//! mapping. This is a single scattering approximation, not secondary visibility.
use crate::{
    model::array,
    scene::{swell, wind_rows},
};
use glam::{vec3, Vec3};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
struct Light {
    p: Vec3,
    intensity: Vec3,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reflections {
    eye: Vec3,
    center: Vec3,
    right: Vec3,
    down: Vec3,
    plane: f32,
    bounds: [f32; 4],
    time: f32,
    amplitude: f32,
    wind: (f32, f32),
    chop: f32,
    scale: f32,
    lights: Vec<Light>,
    variance: f32,
}

fn vector(v: &Value) -> Vec3 {
    Vec3::from_array(array(v, [0.; 3]).map(|a| a as f32))
}
fn factor(v: &Value, k: &str, default: f32) -> f32 {
    v[k].as_f64().map_or(default, |f| f as f32)
}

impl Reflections {
    pub(super) fn read(w: usize, h: usize, camera: &Value, art: &Value) -> Option<Self> {
        let spec = art.get("water_lights")?;
        let eye = vector(&camera["eye_m"]);
        let aim = vector(&camera["target_m"]);
        let dir = (aim - eye).normalize();
        let side = dir.cross(Vec3::Z).normalize();
        let up = side.cross(dir);
        let (s, c) = factor(camera, "roll_deg", 0.).to_radians().sin_cos();
        let mm = factor(camera, "sensor_mm", 36.) / factor(camera, "lens_mm", 36.) / w as f32;
        let right = (side * c + up * s) * mm;
        let down = (side * s - up * c) * mm;
        let center = dir - 0.5 * ((w - 1) as f32 * right + (h - 1) as f32 * down);
        let bounds = array(&spec["bounds_m"], [0.; 4]).map(|x| x as f32);
        let plane = factor(spec, "z_m", 0.);
        let lights = spec["lamps"]
            .as_array()
            .expect("expected lamps")
            .iter()
            .map(|l| {
                let p = vector(&l["position_m"]);
                let intensity = vector(&l["intensity"]);
                assert!(
                    p.is_finite()
                        && p.z > plane
                        && intensity.is_finite()
                        && intensity.min_element() >= 0.
                );
                Light { p, intensity }
            })
            .collect();
        let rough = factor(spec, "roughness", 0.06);
        assert!(bounds[0] < bounds[2] && bounds[1] < bounds[3] && (0.01..=1.).contains(&rough));
        Some(Self {
            eye,
            center,
            right,
            down,
            plane,
            bounds,
            lights,
            variance: rough * rough,
            time: factor(art, "wave_time_s", 0.),
            amplitude: factor(art, "swell_m", 0.),
            wind: factor(art, "wind_heading_deg", 90.).to_radians().sin_cos(),
            chop: factor(art, "wind_rows_m", 0.),
            scale: factor(art, "ray_scale", 1.),
        })
    }
    pub(super) fn sample(&self, x: usize, y: usize, d: f32) -> Vec3 {
        if d > 15000. || d <= 0. {
            return Vec3::ZERO;
        }
        let ray = (self.center + x as f32 * self.right + y as f32 * self.down).normalize();
        let p = self.eye + ray * (d / self.scale);
        let [l, b, r, t] = self.bounds;
        if p.x < l
            || p.x > r
            || p.y < b
            || p.y > t
            || (p.z - self.plane).abs() > 0.08 + self.amplitude + self.chop * 1.2
        {
            return Vec3::ZERO;
        }
        let (mut crest, mut n) = swell(vec3(p.x, p.y, self.plane), self.time, self.amplitude);
        if self.chop > 0. {
            wind_rows(&mut crest, &mut n, self.time, self.chop, self.wind)
        }
        // Reject foreground hulls, quays and sky. Mesh interpolation and the
        // analytic heights can differ a little on coarse triangulations.
        let mask = (1. - ((p.z - crest.z).abs() - 0.022).max(0.) / 0.055).clamp(0., 1.);
        if mask <= 0. {
            return Vec3::ZERO;
        }
        let v = -ray;
        let nv = n.dot(v);
        if nv <= 0. {
            return Vec3::ZERO;
        }
        let mut value = Vec3::ZERO;
        let a2 = self.variance;
        let g1 = |cos: f32| 2. * cos / (cos + (a2 + (1. - a2) * cos * cos).sqrt());
        for light in &self.lights {
            let delta = light.p - p;
            let dist2 = delta.length_squared().max(0.04);
            let wi = delta / dist2.sqrt();
            let nl = n.dot(wi);
            if nl <= 0. {
                continue;
            }
            let h = (wi + v).normalize_or_zero();
            let nh = n.dot(h).clamp(0., 1.);
            if nh < 0.77 {
                continue;
            }
            let q = nh * nh * (a2 - 1.) + 1.;
            let distribution = a2 / (std::f32::consts::PI * q * q);
            let fresnel = 0.02037 + 0.97963 * (1. - v.dot(h).clamp(0., 1.)).powi(5);
            value +=
                light.intensity * (fresnel * distribution * g1(nv) * g1(nl) / (4. * nv * dist2));
        }
        value * mask
    }
}
#[test]
fn specular_local_light_uses_world_hit_and_view() {
    use serde_json::json;
    let camera = json!({"eye_m":[0.,-10.,2.],"target_m":[0.,0.,0.],"lens_mm":35.});
    let art = json!({"water_lights":{"bounds_m":[-10.,-10.,10.,10.],"z_m":0.,
        "lamps":[{"position_m":[0.,10.,2.],"intensity":[1.,0.45,0.18]}]}});
    let f = Reflections::read(401, 241, &camera, &art).unwrap();
    let d = 104_f32.sqrt();
    let result = f.sample(200, 120, d);
    assert!(result.x > result.y && result.y > result.z && result.z > 0.);
    assert_eq!(f.sample(200, 120, d * 0.7), Vec3::ZERO);
    assert_eq!(f.sample(200, 120, 20000.), Vec3::ZERO);
    assert!(Reflections::read(401, 241, &camera, &Value::Null).is_none());
}
