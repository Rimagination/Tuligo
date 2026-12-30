//! Relight a photographed dome. Keep the same radiance and sampling PDF
//! for the primary sky, reflections and diffuse paths.
use glam::{vec3, Vec3};
use serde_json::Value;
use std::f32::consts::{PI, TAU};

pub(super) struct Daylight {
    axis: Vec3,
    disk: Vec3,
    cutoff: f32,
    tint: Vec3,
    edge: Vec3,
    haze: f32,
    strength: f32,
}

fn rgb(v: &Value, default: Vec3) -> Vec3 {
    if v.is_null() {
        return default;
    }
    let c = v.as_array().expect("relight color must be RGB");
    assert_eq!(c.len(), 3);
    let s = Vec3::from_array(std::array::from_fn(|i| {
        c[i].as_f64().expect("RGB number") as f32
    }));
    assert!(s.is_finite() && s.min_element() >= 0.);
    s
}

impl Daylight {
    pub(super) fn new(art: &Value, az: f32, el: f32) -> Option<Self> {
        let cfg = &art["field_relight"];
        if cfg.is_null() {
            return None;
        }
        assert!(cfg.is_object());
        let get = |k: &str, default: f32| art[k].as_f64().map(|f| f as f32).unwrap_or(default);
        let radius = (get("sun_angle", 1.63) * 0.5).to_radians();
        let direct = get("direct", 7.8);
        let strength = get("field_sky", 1.);
        let haze = cfg["horizon_glow"].as_f64().unwrap_or(0.) as f32;
        assert!(radius.is_finite() && (0.2..=35.).contains(&radius.to_degrees()));
        assert!(direct.is_finite() && direct >= 0. && strength.is_finite() && strength > 0.);
        assert!(haze >= 0. && haze.is_finite());
        let cutoff = radius.cos();
        let key = rgb(&cfg["sun_rgb"], Vec3::ONE);
        Some(Self {
            axis: vec3(az.cos() * el.cos(), el.sin(), -az.sin() * el.cos()),
            // Integrated radiance is invariant to the penumbra setting.
            disk: key * (direct / (TAU * (1. - cutoff))),
            cutoff,
            strength,
            haze,
            tint: rgb(&cfg["sky_rgb"], Vec3::ONE),
            edge: rgb(&cfg["horizon_rgb"], Vec3::splat(0.5)),
        })
    }
    pub(super) fn sample(&self, u: f32, v: f32, env: Vec3) -> Vec3 {
        let phi = TAU * u - PI;
        let (s, z) = (v * PI).sin_cos();
        let dir = vec3(s * phi.sin(), z, s * phi.cos());
        let mu = dir.dot(self.axis).clamp(-1., 1.);
        // Compress the photographed solar core into the natural cloud range
        // before installing the new disk. Do not leave a second shadow source.
        let lum = env.dot(vec3(0.2126, 0.7152, 0.0722)).max(0.);
        let cloud = lum / (1. + lum * 0.96);
        let diffuse = env.lerp(Vec3::splat(lum), 0.74) * (cloud / lum.max(1e-6));
        let skyline = (-z.abs() * 4.1).exp();
        let glow = ((mu - 1.) * 3.3).exp() * self.haze;
        let dome =
            diffuse * self.tint + self.edge * (skyline * (0.2 + cloud) + glow * (0.33 + cloud));
        let base = dome * self.strength * (1. + (z * 8.).clamp(-0.82, 0.));
        if mu >= self.cutoff {
            base + self.disk
        } else {
            base
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_requested_disk_survives_with_fixed_energy() {
        assert!(Daylight::new(&serde_json::json!({}), 0., 0.).is_none());
        for angle in [0.55, 2.8, 6.] {
            let src = serde_json::json!({"field_relight":{"sun_rgb":[1.,0.5,0.23]},"sun_angle":angle,"direct":7.});
            let l = Daylight::new(&src, 0., PI / 6.).unwrap();
            // Remove the horizon's diffuse contribution at the same altitude.
            let e = (l.sample(0.75, 1. / 3., Vec3::ZERO)
                - l.sample(0.25, 1. / 3., Vec3::ZERO))
                * TAU * (1. - l.cutoff);
            assert!(e.abs_diff_eq(vec3(7., 3.5, 1.61), 1e-4));
            let hot = l.sample(0.25, 0.18, Vec3::splat(44000.));
            assert!(hot.is_finite() && hot.max_element() < 2.);
            let rim = Vec3::splat(0.234);
            assert!(l
                .sample(0., 0.42, rim)
                .abs_diff_eq(l.sample(1., 0.42, rim), 1e-5));
        }
    }
}
