//! Display-referred print transform for Waterframe motion-picture plates.
//! Usage: filmgrade LOOK.json cube > look.cube
//!        filmgrade LOOK.json bgr < input.bgr > output.bgr
//! BGR input/output is full range, 8 bits per channel, tightly packed.
use glam::{vec3, Vec3};
use rayon::prelude::*;
use serde_json::Value;
use std::io::{self, Read, Write};

fn rgb(v: &Value) -> Result<Vec3, String> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or("expected three RGB coefficients")?;
    let mut c = Vec3::ZERO;
    for (k, x) in a.iter().enumerate() {
        c[k] = x
            .as_f64()
            .filter(|x| x.abs() <= 4.)
            .ok_or("invalid RGB coefficient")? as f32;
    }
    Ok(c)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub(crate) struct Look {
    levels: Vec<f32>,
    shadows: Vec3,
    midtones: Vec3,
    lights: Vec3,
    sat: f32,
    cool: f32,
    warm: f32,
    amount: f32,
}
impl Look {
    pub(crate) fn load(spec: &Value) -> Result<Self, String> {
        let config = spec.as_object().ok_or("expected object")?;
        for key in config.keys() {
            if !matches!(
                key.as_str(),
                "curve"
                    | "shadows"
                    | "midtones"
                    | "highlights"
                    | "saturation"
                    | "cool"
                    | "warm"
                    | "amount"
            ) {
                return Err(format!("unknown control {key}"));
            }
        }
        let scalar = |k: &str, d: f32, max: f64| -> Result<f32, String> {
            match config.get(k) {
                None => Ok(d),
                Some(v) => v
                    .as_f64()
                    .filter(|v| (0.0..=max).contains(v))
                    .map(|v| v as f32)
                    .ok_or_else(|| format!("invalid {k}")),
            }
        };
        let triplet = |k: &str| config.get(k).map_or(Ok(Vec3::ZERO), rgb);
        let levels: Vec<f32> = serde_json::from_value(
            config
                .get("curve")
                .cloned()
                .unwrap_or(serde_json::json!([0., 1.])),
        )
        .map_err(|e| e.to_string())?;
        if levels.len() < 2
            || levels.iter().any(|v| !(0.0..=1.).contains(v))
            || levels.windows(2).any(|p| p[0] > p[1])
        {
            return Err("expected increasing curve in [0,1]".into());
        }
        Ok(Self {
            levels,
            shadows: triplet("shadows")?,
            midtones: triplet("midtones")?,
            lights: triplet("highlights")?,
            sat: scalar("saturation", 1., 3.)?,
            cool: scalar("cool", 0., 1.)?,
            warm: scalar("warm", 0., 1.)?,
            amount: scalar("amount", 1., 1.)?,
        })
    }
    // Equal-spaced samples with monotone cubic Hermite interpolation.
    fn curve(&self, x: f32) -> f32 {
        let v = &self.levels;
        let n = v.len() - 1;
        let z = x.clamp(0., 1.) * n as f32;
        let j = (z as usize).min(n - 1);
        let t = z - j as f32;
        let m = |i: usize| {
            if i == 0 {
                return v[1] - v[0];
            }
            if i == n {
                return v[n] - v[n - 1];
            }
            let (a, b) = (v[i] - v[i - 1], v[i + 1] - v[i]);
            if a + b == 0. {
                0.
            } else {
                2. * a * b / (a + b)
            }
        };
        v[j] + (v[j + 1] - v[j]) * t * t * (3. - 2. * t)
            + t * (1. - t) * ((1. - t) * m(j) - t * m(j + 1))
    }
    fn map(&self, p: Vec3) -> Vec3 {
        let y = p.dot(vec3(0.2126, 0.7152, 0.0722));
        let l = self.curve(y);
        let sh = 1. - smooth(0.095, 0.49, y);
        let hi = smooth(0.43, 0.885, y);
        let taper = smooth(0., 0.083, y) * (1. - smooth(0.848, 1., y));
        let offset =
            (self.shadows * sh + self.midtones * (1. - sh - hi) + self.lights * hi) * taper;
        let c = p - Vec3::splat(y);
        let blues = smooth(0.008, 0.116, p.z - p.x) * self.cool;
        let ambers = smooth(0.036, 0.212, p.x - p.z) * self.warm;
        let selective = vec3(-0.057, 0.014, 0.012) * blues + vec3(0.039, 0.009, -0.039) * ambers;
        // Keep near-black blue unchanged on a neutral curve. Its first 49³
        // lattice step has luminance 0.0722 / 48, below a 0.003 black floor.
        let scale = (l / y.max(f32::EPSILON)).sqrt().clamp(0.69, 1.25);
        let g = Vec3::splat(l) + offset + selective * taper + c * (self.sat * scale);
        p.lerp(g, self.amount).clamp(Vec3::ZERO, Vec3::ONE)
    }
    pub(crate) fn lattice(&self, n: usize) -> Vec<Vec3> {
        (0..n * n * n)
            .into_par_iter()
            .map(|i| {
                self.map(
                    vec3((i % n) as f32, ((i / n) % n) as f32, (i / (n * n)) as f32)
                        / (n - 1) as f32,
                )
            })
            .collect()
    }
}
// Tetrahedral interpolation follows the neutral axis when R=G=B.
pub(crate) fn sample(lut: &[Vec3], n: usize, rgb: Vec3) -> Vec3 {
    let v = rgb * (n - 1) as f32;
    let o = v.floor().min(Vec3::splat((n - 2) as f32));
    let start = o.x as usize + n * (o.y as usize + n * o.z as usize);
    let q = v - o;
    let mut rank = [(q.x, 1), (q.y, n), (q.z, n * n)];
    if rank[1].0 > rank[0].0 {
        rank.swap(0, 1)
    }
    if rank[2].0 > rank[1].0 {
        rank.swap(2, 1)
    }
    if rank[1].0 > rank[0].0 {
        rank.swap(0, 1)
    }
    let [(u, a), (v, b), (w, c)] = rank;
    lut[start] * (1. - u)
        + lut[start + a] * (u - v)
        + lut[start + a + b] * (v - w)
        + lut[start + a + b + c] * w
}
#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut a = std::env::args_os().skip(1);
    let data = std::fs::read(a.next().ok_or("expected LOOK.json then cube or bgr")?)?;
    let look = Look::load(&serde_json::from_slice(&data)?)?;
    let mode = a.next().ok_or("missing mode")?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    let n = 49;
    let table = look.lattice(n);
    if mode == "cube" {
        writeln!(out, "LUT_3D_SIZE {n}")?;
        for c in table {
            writeln!(out, "{:0.7} {:0.7} {:0.7}", c.x, c.y, c.z)?;
        }
    } else if mode == "bgr" {
        let mut input = io::stdin().lock();
        let mut buf = vec![0u8; 3 * 1024 * 128];
        let mut left = 0;
        loop {
            let size = input.read(&mut buf[left..])?;
            if size == 0 {
                break;
            }
            let count = left + size;
            left = count % 3;
            let len = count - left;
            buf[..len].par_chunks_mut(3 * 4096).for_each(|chunk| {
                for p in chunk.chunks_exact_mut(3) {
                    let c = vec3(p[2] as f32, p[1] as f32, p[0] as f32) / 255.;
                    let q = (sample(&table, n, c) * 255.).round();
                    p.copy_from_slice(&[q.z as u8, q.y as u8, q.x as u8]);
                }
            });
            out.write_all(&buf[..len])?;
            buf.copy_within(len..count, 0);
        }
        if left != 0 {
            return Err("truncated pixel".into());
        }
    } else {
        return Err("expected cube or bgr".into());
    }
    out.flush()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn bypass_preserves_channels_and_boundaries() {
        let look = Look::load(&json!({})).unwrap();
        let n = 49;
        let table = look.lattice(n);
        for i in 0..=255 {
            let x = i as f32 / 255.;
            for c in [
                Vec3::splat(x),
                vec3(x, 1., 0.),
                vec3(0.6, x, 1. - x),
                vec3(0., 0., x),
            ] {
                assert!(sample(&table, n, c).abs_diff_eq(c, 1e-5))
            }
        }
    }
    #[test]
    fn curve_is_monotone_and_input_checked() {
        let l = Look::load(&json!({"curve":[0.,0.09,0.09,0.92,1.]})).unwrap();
        let mut last = 0.;
        for i in 0..=1024 {
            let x = l.curve(i as f32 / 1024.);
            assert!(x >= last - 1e-6);
            last = x
        }
        for v in [
            json!({"curve":[1.,0.]}),
            json!({"amount":-1}),
            json!({"shadows":[1.,1.]}),
            json!({"sat":1}),
        ] {
            assert!(Look::load(&v).is_err())
        }
    }
}
