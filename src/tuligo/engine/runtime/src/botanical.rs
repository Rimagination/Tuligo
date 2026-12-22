//! Deterministic, instanced foreground planting. All coordinates in metres, Z up.
use crate::garden::{Batch, Paint};
use crate::model::Mesh;
use glam::{vec3, Mat4, Quat, Vec3};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde_json::Value;
use std::collections::HashMap;
use std::f32::consts::TAU;

fn dir(phi: f32) -> Vec3 {
    vec3(phi.cos(), phi.sin(), 0.)
}
fn blade(m: &mut Mesh, p: Vec3, d: Vec3, len: f32, width: f32, lift: f32) {
    let v = Vec3::Z.cross(d).normalize_or(Vec3::X) * width;
    let mid = p + len * (0.46 * d + lift * Vec3::Z);
    let end = p + d * len;
    let crease = mid + Vec3::Z * (width * 0.28);
    m.tri(p, crease, mid + v);
    m.tri(p, mid - v, crease);
    m.tri(crease, end, mid + v);
    m.tri(crease, mid - v, end);
}
fn stem(m: &mut Mesh, p: Vec3, q: Vec3, r: f32) {
    for i in 0..4 {
        let a = r * dir(i as f32 * TAU / 4.);
        let b = Vec3::Z.cross(a);
        m.quad(p + a, p + b, q + b * 0.32, q + a * 0.32);
    }
}
fn flower(m: &mut Mesh, p: Vec3, scale: f32, r: &mut StdRng) {
    let tilt = Quat::from_rotation_z(r.gen_range(0.0..TAU))
        * Quat::from_rotation_x(r.gen_range(0.05..1.18));
    let a = r.gen_range(0.0..TAU);
    for i in 0..18 {
        let k = i as f32 / 18.;
        let u = a + i as f32 * 2.39996;
        let d = dir(u);
        let radial = 0.14 + 0.89 * k;
        let pt = |v: Vec3| p + tilt * (v * scale);
        let start = pt(d * radial * 0.28 + Vec3::Z * (0.05 - 0.38 * k));
        let mut prev = start;
        for j in 0..=4 {
            let t = j as f32 * 0.5 - 1.;
            let q = pt(dir(u + 0.756 * t) * radial * (1. - 0.193 * t * t)
                + Vec3::Z * (0.809 - 0.679 * k - 0.22 * t * t + r.gen_range(-0.054..0.046)));
            if j > 0 {
                m.tri(start, prev, q);
            }
            prev = q;
        }
    }
}
fn bush(index: usize) -> Vec<Mesh> {
    let mut r = StdRng::seed_from_u64(71147 + index as u64);
    let mut parts = (0..7).map(|_| Mesh::default()).collect::<Vec<_>>();
    for i in 0..22 {
        let d = dir(i as f32 * 2.4 + r.gen_range(-0.39..0.39));
        let top = d * r.gen_range(0.06..0.395) + Vec3::Z * r.gen_range(0.34..0.784);
        let origin = d * 0.09;
        stem(&mut parts[0], origin, top, 0.006);
        for j in 0..19 {
            let base = origin.lerp(top, 0.16 + j as f32 * 0.043);
            let arm = dir(j as f32 * 2.456 + i as f32 * 2.2);
            let mid = base + arm * r.gen_range(0.035..0.145) + Vec3::Z * r.gen_range(0.013..0.083);
            let slot = r.gen_range(1..4);
            blade(
                &mut parts[slot],
                base,
                (mid - base).normalize(),
                (mid - base).length(),
                0.006,
                0.06,
            );
            for k in [-1., 0., 1.] {
                let aim = (arm + k * Vec3::Z.cross(arm) + Vec3::Z * r.gen_range(-0.86..0.767))
                    .normalize();
                blade(
                    &mut parts[slot],
                    mid,
                    aim,
                    r.gen_range(0.054..0.121),
                    r.gen_range(0.016..0.041),
                    0.138,
                );
            }
        }
        if r.gen_bool(0.65) {
            for _ in 0..r.gen_range(1..4) {
                let p = top
                    + dir(r.gen_range(0.0..TAU)) * r.gen_range(0.0..0.074)
                    + Vec3::Z * r.gen_range(-0.024..0.055);
                let k = if r.gen_bool(0.67) {
                    4 + index % 3
                } else {
                    r.gen_range(4..7)
                };
                flower(&mut parts[k], p, r.gen_range(0.027..0.068), &mut r);
            }
        }
    }
    parts
}
fn transform(p: Vec3, s: f32, angle: f32) -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::splat(s), Quat::from_rotation_z(angle), p)
}
pub fn populate(spec: &Value, output: &mut Vec<Batch>, mats: &mut HashMap<String, Paint>) {
    let Some(beds) = spec["beds"].as_array() else {
        return;
    };
    let mut rng = StdRng::seed_from_u64(8923);
    let density = spec["density"].as_f64().unwrap_or(1.).clamp(0., 2.) as f32;
    let mut add = |name: String, mesh: Mesh, col: [f32; 3], instances: Vec<Mat4>| {
        if instances.is_empty() || mesh.f.is_empty() {
            return;
        }
        mats.insert(name.clone(), (col, 0.81, 0., u32::MAX));
        output.push((name, mesh, instances));
    };
    let mut shrubs: [Vec<Mat4>; 5] = Default::default();
    let mut blades: [Vec<Mat4>; 4] = Default::default();
    let mut fallen: [Vec<Mat4>; 3] = Default::default();
    for row in beds {
        let field = |i: usize| row[i].as_f64().expect("bed coordinate") as f32;
        let (x, y, w, h, scale) = (field(0), field(1), field(2), field(3), field(4));
        assert!(w > 0. && h > 0. && w * h <= 600. && scale.is_finite());
        let count = if scale > 0. {
            (w * h * 1.78 * density).ceil() as usize
        } else if scale == 0. {
            (w * h * 2.13).ceil() as usize
        } else {
            (w * h * 1.3 * density).ceil() as usize
        };
        for _ in 0..count {
            let px = x + rng.gen_range(-0.5..0.5) * w;
            let py = y + rng.gen_range(-0.5..0.5) * h;
            let ang = rng.gen_range(0.0..TAU);
            if scale > 0. {
                let slot = rng.gen_range(0..5);
                shrubs[slot].push(transform(
                    vec3(px, py, -0.045),
                    scale * rng.gen_range(0.54..1.21),
                    ang,
                ));
            } else if scale == 0. {
                let slot = rng.gen_range(0..4);
                blades[slot].push(transform(
                    vec3(px, py, -0.022),
                    rng.gen_range(0.72..1.15),
                    ang,
                ));
            } else {
                let slot = rng.gen_range(0..3);
                fallen[slot].push(transform(
                    vec3(px, py, -scale + 0.002),
                    rng.gen_range(0.43..1.22),
                    ang,
                ));
            }
        }
    }
    for (j, instances) in shrubs.into_iter().enumerate() {
        if instances.is_empty() {
            continue;
        }
        let palette = [
            [0.034, 0.043, 0.013],
            [0.044, 0.123, 0.019],
            [0.084, 0.201, 0.03],
            [0.025, 0.083, 0.022],
            [0.812, 0.081, 0.156],
            [0.96, 0.54, 0.571],
            [0.976, 0.854, 0.672],
        ];
        for (i, mesh) in bush(j).into_iter().enumerate() {
            add(format!("rose_{j}_{i}"), mesh, palette[i], instances.clone());
        }
    }
    for (i, instances) in blades.into_iter().enumerate() {
        if instances.is_empty() {
            continue;
        }
        let mut mesh = Mesh::default();
        for _ in 0..310 {
            let p = vec3(
                rng.gen_range(-0.475..0.475),
                rng.gen_range(-0.475..0.475),
                0.,
            );
            let d = dir(rng.gen_range(0.0..TAU));
            let v = 0.004 * d;
            let top = p + Vec3::Z * rng.gen_range(0.025..0.121) + 0.024 * d + Vec3::X * 0.018;
            mesh.tri(p - v, p + v, top);
        }
        add(
            format!("meadow_{i}"),
            mesh,
            [
                [0.12, 0.22, 0.023],
                [0.078, 0.176, 0.022],
                [0.16, 0.254, 0.059],
                [0.086, 0.198, 0.04],
            ][i],
            instances,
        );
    }
    for (i, instances) in fallen.into_iter().enumerate() {
        let mut m = Mesh::default();
        blade(&mut m, Vec3::ZERO, Vec3::X, 0.102, 0.026, 0.13);
        add(
            format!("litter_{i}"),
            m,
            [
                [0.201, 0.147, 0.036],
                [0.14, 0.17, 0.018],
                [0.46, 0.248, 0.054],
            ][i],
            instances,
        );
    }
}
