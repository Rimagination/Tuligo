//! Opt-in architectural surface finishing and sky radiance. No image-space masks.
use crate::finish::noise;
use glam::{vec3, Vec3};
use image::RgbaImage;
use rayon::prelude::*;

fn ramp(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn rng(x: i32, y: i32) -> f32 {
    let k = (x as u32).wrapping_mul(1640531527) ^ (y as u32).wrapping_mul(2654435789);
    let k = (k ^ (k >> 16)).wrapping_mul(0x7feb352d);
    let k = (k ^ (k >> 15)).wrapping_mul(0x846ca68b);
    (k ^ (k >> 16)) as f32 / 2147483648. - 1.
}
pub fn sky(phi: f32, z: f32, strength: f32, cos_sun: f32) -> Vec3 {
    let q = (1. - z * z).max(0.).sqrt() / (z + 0.14);
    let (u, v) = (0.364 + q * phi.sin() * 0.061, 0.44 + q * phi.cos() * 0.04);
    let mut f = 0.;
    for (i, weight) in [0.58, 0.33, 0.2, 0.115, 0.056, 0.03, 0.016]
        .iter()
        .enumerate()
    {
        f += weight * noise(u + 0.047 * i as f32, v, 7 << i, 12 << i);
    }
    let horizon = vec3(1.27, 1.48, 1.64);
    let zenith = vec3(0.058, 0.211, 0.55);
    let blue = zenith.lerp(horizon, (-5.9 * z).exp());
    let coverage = ramp(f + strength * 0.4, 0.168, 0.574);
    let scatter = vec3(1.99, 2.08, 2.22) * (1. - 0.31 * ramp(f, 0.29, 0.9));
    blue.lerp(scatter, coverage * ramp(z, 0.015, 0.21))
        + vec3(0.24, 0.19, 0.135) * cos_sun.max(0.).powf(4.)
}
pub fn lens(pixel: Vec3, index: usize, w: usize, h: usize, amount: f32) -> Vec3 {
    let (x, y) = ((index % w) as i32, (index / w) as i32);
    let a = x as f32 / w as f32 - 0.5;
    let b = (y as f32 - h as f32 * 0.5) / w as f32;
    let falloff = 1. - amount * 0.386 * (a * a + b * b);
    let grain = (rng(x, y) + rng(x + 3163, y + 7) + rng(y + 3, x + 171)) * 0.0054 * amount;
    (pixel * falloff + Vec3::splat(grain)).clamp(Vec3::ZERO, Vec3::ONE)
}

// Synthesize albedo, roughness and normals at the same UV coordinates.
// Paving uses a periodic, staggered course pattern over the material's mineral grain.
pub fn surface(base: &mut RgbaImage, normal: &mut RgbaImage, mr: &mut [u8], kind: &str, wear: f32) {
    let (w, h) = (base.width() as usize, base.height() as usize);
    let old = kind == "old_paving";
    let paving = kind == "flagstone" || old;
    let base_px: &mut [u8] = base.as_mut();
    let normals: &mut [u8] = normal.as_mut();
    base_px
        .par_chunks_exact_mut(4)
        .zip(normals.par_chunks_exact_mut(4))
        .zip(mr.par_chunks_exact_mut(4))
        .enumerate()
        .for_each(|(i, ((p, n), mat))| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let fine = rng(x, y);
            let cloud =
                noise(u, v, 4, 5) * 0.58 + noise(u, v, 13, 12) * 0.33 + noise(u, v, 46, 47) * 0.19;
            let chip = noise(u, v, 103, 124) * 0.74 + fine * 0.43;
            let streak =
                noise(u, v, 37, 3) * 0.35 + noise(u, v, 101, 4) * 0.24 + noise(u, v, 13, 6) * 0.41;
            let mut tint = cloud;
            let (value, bump, rough) = if paving {
                let yy = v * 15. + 0.011 * chip + 0.005 * cloud;
                let row = (yy.floor() as i32).rem_euclid(15);
                let xx = u * 10. + 0.51 * rng(row, 21) + 0.006 * chip;
                let cell = rng((xx.floor() as i32).rem_euclid(10), row);
                let edge = f32::min((yy - yy.round()).abs(), 1.5 * (xx - xx.round()).abs());
                let line = 1. - ramp(edge, 0.0025, 0.023 + chip * 0.006);
                let crust = 1. - ramp(edge, 0.012, 0.086);
                let quartz = ramp(chip, 0.72, 0.9);
                tint += cell * 0.6;
                let g = 0.5 * (xx - xx.round()).signum() * crust;
                if old {
                    let stain = ramp(cloud + chip * 0.12 + 0.21 * cell, 0.10, 0.71);
                    let near_x = (xx - xx.round()).abs() * 1.5 < (yy - yy.round()).abs();
                    n[0] = (128. + 7. * chip + if near_x { 9. * g } else { 0. }) as u8;
                    n[1] = (128.
                        + 6. * fine
                        + if !near_x {
                            5. * crust * (yy - yy.round()).signum()
                        } else {
                            0.
                        }) as u8;
                    n[2] = 255;
                    (
                        151. + 13. * cell
                            + 17. * fine
                            + wear * (9. * cloud - 18. * stain - 6. * crust)
                            - line * (31. + chip * 14.)
                            + 10. * quartz,
                        0.,
                        171. + cell * 14. + 11. * stain,
                    )
                } else {
                    n[0] = (128. + 18. * g + chip * 7.) as u8;
                    n[1] = (128. + 12. * (yy - yy.round()).signum() * crust + fine * 8.) as u8;
                    n[2] = 254;
                    (
                        157. + wear
                            * (cell * 16. + cloud * 21. + fine * 13. - 9. * crust + 10. * quartz)
                            - line * 55.,
                        0.,
                        195.,
                    )
                }
            } else {
                let mineral = 0.28 * (p[1] as f32 - 165.);
                let blemish = ramp(cloud * 0.86 + streak * 0.44 + chip * 0.23, 0.33, 0.82);
                let pinholes = ramp(chip, 0.92, 1.12);
                let dust = if kind == "base_stone" { 1. } else { 0. };
                let wash = noise(u, v, 5, 7) + 0.38 * streak;
                let damp = ramp(wash, 0.09, 0.56) * dust;
                let weather = 6. * cloud + 3. * fine
                    - 17. * blemish
                    - 23. * pinholes
                    - 15. * damp
                    - 4. * streak;
                if kind == "drum_stone" {
                    let z = (v - 0.073).max(0.);
                    let runoff = noise(u, v, 68, 2) + 0.35 * noise(u, v, 186, 9);
                    let tide = (-z / (0.016 + 0.009 * runoff + 0.002 * chip).max(0.004)).exp();
                    let foot = tide * (36. + 17. * streak + fine * 13.) + 28. * (-z * 219.).exp();
                    let rain = ramp(runoff + cloud * 0.28 + chip * 0.2, 0.21, 0.8);
                    tint -= tide * 0.67;
                    (
                        199. + mineral + wear * (weather * 0.89 - rain * 8. + 5. * cloud) - foot,
                        5.1 * chip * wear,
                        179. - 17. * tide,
                    )
                } else {
                    (
                        205. + mineral + weather * wear - 27. * dust,
                        2.7 * chip * wear,
                        187.,
                    )
                }
            };
            for c in 0..3 {
                p[c] = (value + tint * [4., 0., -6.][c] * wear)
                    .round()
                    .clamp(0., 255.) as u8;
            }
            n[0] = (n[0] as f32 + bump).clamp(0., 255.) as u8;
            n[1] = (n[1] as f32 + fine * bump).clamp(0., 255.) as u8;
            mat[1] = (rough + cloud * 27. + chip * 14.).clamp(48., 255.) as u8;
            mat[2] = 0;
        });
}
#[test]
fn angular_sky_wraps_and_varies() {
    let p = std::f32::consts::PI;
    assert!(sky(-p, 0.43, 0.7, 0.).distance(sky(p, 0.43, 0.7, 0.)) < 0.0001);
    assert!(sky(0., 0.1, 0.6, 0.).distance(sky(0., 0.8, 0.6, 0.)) > 0.1);
}
