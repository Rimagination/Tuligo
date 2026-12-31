//! Periodic fBm, formwork relief and grain in real-world UV coordinates.
use crate::settings::*;
use glam::vec3;
use rayon::prelude::*;
fn hash(x: i32, y: i32) -> f32 {
    let mut k = (x as u32).wrapping_mul(0x92d68ca2) ^ (y as u32).wrapping_mul(0xa1ba6735);
    k = (k ^ (k >> 16)).wrapping_mul(0x85ebca6b);
    k = (k ^ (k >> 13)).wrapping_mul(0xc2b2ae35);
    (k ^ (k >> 16)) as f32 / 2147483648. - 1.
}
pub fn noise(x: f32, y: f32, m: i32, n: i32) -> f32 {
    let u = x * m as f32;
    let v = y * n as f32;
    let i = u.floor() as i32;
    let j = v.floor() as i32;
    let a = |x: i32, y: i32| hash(x.rem_euclid(m), y.rem_euclid(n));
    let smooth = |z: f32| z * z * (3. - 2. * z);
    let t = smooth(u - i as f32);
    let s = smooth(v - j as f32);
    (a(i, j) * (1. - t) + a(i + 1, j) * t) * (1. - s)
        + (a(i, j + 1) * (1. - t) + a(i + 1, j + 1) * t) * s
}
/// Periodic, linear, mean-neutral diffuse variation for untextured meshes.
/// The GPU multiplies this map by twice the base reflectance.
pub fn mottling(amount: f32) -> Vec<u8> {
    let mut map = vec![0; 1024 * 1024 * 4];
    map.par_chunks_exact_mut(4).enumerate().for_each(|(i, rgba)| {
        let x = (i % 1024) as f32 / 1024.;
        let y = (i / 1024) as f32 / 1024.;
        let grain = 0.45 * noise(x, y, 13, 14)
            + 0.50 * noise(x, y, 39, 42)
            + 0.32 * noise(x, y, 108, 117)
            + 0.29 * noise(x, y, 236, 248)
            + 0.25 * hash(i as i32, 42);
        let v = ((1. + grain * amount) * 127.5).round() as u8;
        rgba.copy_from_slice(&[v, v, v, 255]);
    });
    map
}
fn groove(t: f32, w: f32) -> f32 {
    let u = (t - t.round()).abs();
    1. - (u / w).min(1.)
}
pub fn finish(im: &mut image::RgbaImage, tag: &str) {
    let w = im.width() as usize;
    let h = im.height() as usize;
    let (cast, grass) = (knob("cast", 0.5), knob("grass", 0.6));
    let mow = knob("mow", 0.);
    let raw: &mut [u8] = im.as_mut();
    raw.par_chunks_exact_mut(4).enumerate().for_each(|(i, c)| {
        let u = (i % w) as f32 / w as f32;
        let v = (i / w) as f32 / h as f32;
        let r = noise(u, v, 6, 5);
        let mid = noise(u, v, 21, 16);
        let tex = noise(u, v, 68, 57);
        let (gain, tint) = if tag.starts_with("concrete") {
            let seam = groove(u * 4., 0.008).max(groove(v * 8., 0.012));
            let tie = (((u * 8. + 0.5).fract() - 0.5).abs() - 0.205).abs();
            let hole = ((tie * tie + ((v * 8.).fract() - 0.5).powi(2)).sqrt() / 0.022).min(1.);
            let streak = noise(u, v, 123, 4) * (0.5 + 0.5 * mid);
            let panel = hash((u * 4.) as i32, (v * 8.) as i32);
            (
                1. + cast
                    * (0.09 * r + 0.067 * tex + 0.14 * streak + 0.056 * panel
                        - 0.57 * seam
                        - 0.46 * (1. - hole)),
                [1., 1., 1.],
            )
        } else if tag.starts_with("grass") {
            let a = noise(u, v, 147, 113);
            let patch = noise(u, v, 4, 3);
            (
                1. + grass * (0.16 * r + 0.14 * mid + 0.10 * tex + 0.11 * a + 0.12 * patch)
                    + mow
                        * (0.045
                            * ((3. * u + 2. * v) * std::f32::consts::TAU + 0.13 * r)
                                .sin()
                                .tanh()
                            + 0.026 * noise(u, v, 38, 5)),
                [1. + grass * 0.18 * patch, 1., 1. - grass * 0.17 * patch],
            )
        } else {
            (1. + 0.09 * r + 0.05 * mid + 0.047 * tex, [1., 1., 1.])
        };
        for k in 0..3 {
            c[k] = (c[k] as f32 * gain * tint[k]).clamp(0., 255.) as u8;
        }
    });
}
pub fn relief() -> Vec<u8> {
    let cast = knob("cast", 0.5);
    let mut bytes = vec![0u8; 1024 * 1024 * 4];
    bytes
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(i, p)| {
            let u = (i % 1024) as f32 / 1024.;
            let v = (i / 1024) as f32 / 1024.;
            let axis = |t: f32| (t - t.round()).signum() * groove(t, 0.016);
            let x = hash(i as i32, 31) * 0.04 + 0.021 * noise(u, v, 45, 5) - 0.27 * axis(u * 4.);
            let y = hash(i as i32, 77) * 0.042 + 0.017 * noise(u, v, 7, 47) - 0.22 * axis(v * 8.);
            let n = vec3(x * cast, y * cast, 1.).normalize() * 127.5 + 127.5;
            p.copy_from_slice(&[n.x as u8, n.y as u8, n.z as u8, 255]);
        });
    bytes
}
