//! Offline texture baker for the Yan UV charts. No external crates.
//! stdin: sRGB chart, then a 33x45 grid of little-endian log irradiance.
//! stdout: skin base color, tangent normal, MR, two RGBA hair atlases,
//! fiber normals and radial iris color. Dimensions match portrait.py.
use std::f32::consts::{PI, TAU};
use std::io::{self, Read, Write};

fn sat(x: f32) -> f32 {
    x.clamp(0., 1.)
}
fn ramp(x: f32) -> f32 {
    let t = sat(x);
    t * t * (3. - 2. * t)
}
fn byte(x: f32) -> u8 {
    x.round().clamp(0., 255.) as u8
}
fn noise(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(747796405) ^ (y as u32).wrapping_mul(2891336453);
    n = (n ^ (n >> 16)).wrapping_mul(2246822519);
    n = (n ^ (n >> 13)).wrapping_mul(3266489917);
    ((n ^ (n >> 16)) >> 8) as f32 / 8388608. - 1.
}
fn normal(dx: f32, dy: f32) -> [u8; 3] {
    let k = 127.5 / (1. + dx * dx + dy * dy).sqrt();
    [byte(127.5 + k * dx), byte(127.5 + k * dy), byte(127.5 + k)]
}
fn gaussian(x: f32, y: f32, w: f32, h: f32) -> f32 {
    (-(x / w).powi(2) - (y / h).powi(2)).exp()
}
fn skin(out: &mut impl Write) -> io::Result<()> {
    let (w, h) = (1086, 1448);
    let mut raw = vec![0; w * h * 3];
    let mut data = [0; 33 * 45 * 4];
    let mut input = io::stdin().lock();
    input.read_exact(&mut raw)?;
    input.read_exact(&mut data)?;
    let grid: Vec<f32> = data
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let mut n = Vec::with_capacity(raw.len());
    let mut mr = Vec::with_capacity(raw.len());
    for (i, rgb) in raw.chunks_exact_mut(3).enumerate() {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let (a, b) = (x * 32. / w as f32, y * 44. / h as f32);
        let j = (b.floor() as usize) * 33 + a.floor() as usize;
        let row = |k: usize| grid[k] + a.fract() * (grid[k + 1] - grid[k]);
        let illum = row(j) * (1. - b.fract()) + row(j + 33) * b.fract();
        // Bound single-view correction. Retain pigmentation and makeup.
        let k = (-illum.clamp(-0.32, 0.30) / 2.2).exp();
        for c in rgb {
            *c = byte(*c as f32 * k);
        }
        let u = x - 544.;
        let nose = gaussian(u, y - 713., 78., 110.);
        let lip = gaussian(u, y - 892., 117., 43.);
        let t_zone = gaussian(u, y - 370., 142., 142.);
        let (ix, iy) = (x as i32, y as i32);
        let pore = |i, j| noise(i, j) + 0.55 * noise(i / 2, j / 2);
        let gain = (0.052 + 0.022 * nose - 0.024 * lip) * (1. - 0.28 * ramp((y - 1070.) / 110.));
        let du = gain * (pore(ix - 1, iy) - pore(ix + 1, iy));
        let dv = gain * (pore(ix, iy - 1) - pore(ix, iy + 1));
        n.extend(normal(du, dv));
        let r = 0.575 - 0.145 * nose - 0.224 * lip - 0.073 * t_zone + 0.025 * pore(ix, iy);
        mr.extend([255, byte(255. * r), 0]);
    }
    out.write_all(&raw)?;
    out.write_all(&n)?;
    out.write_all(&mr)
}
fn hair(out: &mut impl Write) -> io::Result<()> {
    let mut cards = Vec::new();
    let mut roots = Vec::new();
    let mut n = Vec::new();
    for j in 0..512 {
        for i in 0..1024 {
            let x = (i as f32 + 0.5) / 1024.;
            let v = (j as f32 + 0.5) / 512.;
            let u = x + 0.0024 * (x * 47. + v * 5.7).sin() + 0.0017 * (x * 21. - v * 8.).sin();
            let strand = (u * 721.).floor() as i32;
            let wave = (TAU * u * 377.).sin();
            let rand = noise(strand, 137);
            let edge = (2. * (8. * x).fract() - 1.).abs();
            let alpha = ramp((0.98 - edge + rand * 0.21) / 0.44)
                * ramp((v + rand * 0.045) / 0.12)
                * ramp((1. - v + rand * 0.05) / 0.19)
                * sat(0.69 + rand * 0.47 + 0.18 * wave);
            let root = ramp((v - 0.163 - 0.105 * rand - 0.029 * (u * 75.).cos()) / 0.205)
                * ramp((1. - x + 0.021 * rand) / 0.084);
            let group = noise((u * 92.) as i32, 9);
            let c = 22. + 7. * rand + 4. * wave + 4.2 * group + 3. * (u * 97. + v * 5.).cos();
            let rgb = [byte(c), byte(c * 0.98), byte(c * 1.12 + 1.5)];
            cards.extend(rgb);
            cards.push(byte(255. * alpha));
            roots.extend(rgb);
            roots.push(byte(255. * root));
            n.extend(normal(
                0.26 * wave + 0.16 * rand + 0.08 * group,
                0.014 * noise(i, j),
            ));
        }
    }
    out.write_all(&cards)?;
    out.write_all(&roots)?;
    out.write_all(&n)
}
fn iris(out: &mut impl Write) -> io::Result<()> {
    let mut rgb = Vec::new();
    for j in 0..512 {
        for i in 0..512 {
            let x = (i as f32 - 255.5) / 256.;
            let y = (j as f32 - 255.5) / 256.;
            let r = x.hypot(y);
            let a = y.atan2(x);
            let angle = (a + PI) / TAU + 0.0025 * (19. * r + 13. * a).sin();
            let ray = noise((angle * 385.) as i32, 2) + 0.58 * noise((angle * 91.) as i32, 4);
            let collarette = 0.55 + 0.035 * (31. * a + 0.45 * (59. * a).sin()).cos();
            let f = ramp((1. - r) / 0.17) * ramp((r - 0.36) / 0.14);
            let c = f
                * (1.
                    + 0.28 * ray
                    + 0.28 * gaussian(r - collarette, 0., 0.035, 1.)
                    + 0.07 * noise(i, j));
            rgb.extend([
                byte(30. + 61. * c),
                byte(22. + 38. * c),
                byte(25. + 20. * c),
            ]);
        }
    }
    out.write_all(&rgb)
}
fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    skin(&mut out)?;
    hair(&mut out)?;
    iris(&mut out)?;
    out.flush()
}
