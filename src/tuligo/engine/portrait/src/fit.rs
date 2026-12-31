//! Offline GNM fitting. Share neutral identity across views and solve a
//! separate weak-perspective camera for each image. All lengths are mm.
use crate::{landmarks, Result};
use glam::{DQuat, DVec2 as U, DVec3 as V};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

const N: usize = 17821;
const K: usize = 64;
fn tensor(path: &Path, key: &str, ty: &str) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut f = zip.by_name(&format!("{key}.npy"))?;
    let mut data = Vec::new();
    f.by_ref().take(80_000_000).read_to_end(&mut data)?;
    if !data.starts_with(b"\x93NUMPY\x01\0") || data.len() < 10 {
        return Err("expected NPY v1".into());
    }
    let offset = 10 + u16::from_le_bytes([data[8], data[9]]) as usize;
    let header = std::str::from_utf8(data.get(10..offset).ok_or("short NPY")?)?;
    if !header.contains(ty) || !header.contains("'fortran_order': False") {
        return Err(format!("unexpected {key}: {header}").into());
    }
    data.drain(..offset);
    Ok(data)
}
fn vectors(path: &Path, key: &str) -> Result<Vec<V>> {
    let b = tensor(path, key, "<f4")?;
    let get = |p: &[u8]| f32::from_le_bytes(p[..4].try_into().unwrap()) as f64 * 1000.;
    Ok(b.chunks_exact(12)
        .take(K * N)
        .map(|p| V::new(get(p), get(&p[4..]), get(&p[8..])))
        .collect())
}

struct View {
    pixels: Vec<[f64; 3]>,
    scale: f64,
    rot: DQuat,
    shift: U,
}
impl View {
    fn from_photo(model: &Path, img: &Path, measure: Option<&Path>) -> Result<Self> {
        let rgb = image::open(img)?.to_rgb8();
        let (side, origin) = if let Some(measure) = measure {
            // Use only the bounds of the previous landmarks for the initial crop.
            let raw = tensor(measure, "pixels", "<f8")?;
            let mut lo = U::splat(f64::MAX);
            let mut hi = U::splat(f64::MIN);
            let num = |v: &[u8]| f64::from_le_bytes(v[..8].try_into().unwrap());
            for p in raw.chunks_exact(24).take(468) {
                let uv = U::new(num(p), num(&p[8..]));
                lo = lo.min(uv);
                hi = hi.max(uv);
            }
            let side = ((hi - lo).max_element() * 1.2).round() as u32;
            let origin = ((lo + hi - U::splat(side as f64)) * 0.5).round();
            (side, origin)
        } else {
            let side = rgb.width().min(rgb.height());
            (
                side,
                U::new(
                    ((rgb.width() - side) / 2) as f64,
                    ((rgb.height() - side) / 2) as f64,
                ),
            )
        };
        if side < 32
            || origin.min_element() < 0.
            || origin.x + side as f64 > rgb.width() as f64
            || origin.y + side as f64 > rgb.height() as f64
        {
            return Err("portrait crop exceeds frame".into());
        }
        let face = image::imageops::crop_imm(&rgb, origin.x as u32, origin.y as u32, side, side)
            .to_image();
        let roi = image::imageops::resize(&face, 448, 448, image::imageops::FilterType::Triangle);
        let pixels = landmarks::detect(
            &model.join("libLiteRt.dll"),
            &model.join("glr.tflite"),
            roi.as_raw(),
        )?;
        let mut sigma: Vec<_> = pixels.iter().map(|p| p[2]).collect();
        sigma.sort_by(f64::total_cmp);
        println!(
            "{}: 729 GLR points, median sigma {:.2}px",
            img.display(),
            sigma[364]
        );
        Ok(Self {
            pixels,
            scale: 1.85,
            rot: DQuat::IDENTITY,
            shift: U::new(224., 220.),
        })
    }
    fn project(&self, p: V) -> U {
        (self.rot * p).truncate() * U::new(self.scale, -self.scale) + self.shift
    }
}

fn solve(mut mat: Vec<f64>, mut rhs: Vec<f64>) -> Result<Vec<f64>> {
    let n = rhs.len();
    for i in 0..n {
        let d = mat[i * n + i];
        if d <= 1e-10 || !d.is_finite() {
            return Err("singular fit".into());
        }
        for j in i + 1..n {
            let s = mat[j * n + i] / d;
            for k in i + 1..n {
                mat[j * n + k] -= s * mat[i * n + k]
            }
            rhs[j] -= s * rhs[i];
        }
    }
    for i in (0..n).rev() {
        for j in i + 1..n {
            rhs[i] -= rhs[j] * mat[i * n + j]
        }
        rhs[i] /= mat[i * n + i];
    }
    Ok(rhs)
}
fn apply_basis(mean: &[V], basis: &[V], coeff: &[f64]) -> Vec<V> {
    let mut p = mean.to_vec();
    for (channel, &w) in basis.chunks_exact(N).zip(coeff) {
        for (v, d) in p.iter_mut().zip(channel) {
            *v += *d * w
        }
    }
    p
}
fn optimize(
    mean: &[V],
    basis: &[V],
    idx: &[usize],
    views: &mut [View],
) -> Result<(Vec<f64>, Vec<f64>)> {
    let mut coeff = vec![0.; K];
    let mut errors = Vec::new();
    for iter in 0..17 {
        let count = if iter < 4 { 0 } else { K };
        let dim = count + 6 * views.len();
        let mut normal = vec![0.; dim * dim];
        let mut rhs = vec![0.; dim];
        let mut j = vec![U::ZERO; dim];
        let mut err = vec![];
        let shape = apply_basis(mean, basis, &coeff);
        for (k, v) in views.iter().enumerate() {
            let start = count + k * 6;
            j.fill(U::ZERO);
            let axis = U::new(v.scale, -v.scale);
            for (i, &id) in idx.iter().enumerate() {
                let [x, y, sigma] = v.pixels[i];
                let pt = shape[id] - V::new(0., 278., 100.);
                let q = v.rot * pt;
                let res = U::new(x, y) - v.project(pt);
                // Hold out a fixed one in seven landmarks to check reprojection.
                if i % 7 == 0 {
                    err.push(res.length());
                    continue;
                }
                let w = 1. / (1. + (sigma / 2.).powi(2)) * (5. / res.length().max(5.));
                for b in 0..count {
                    j[b] = (v.rot * basis[b * N + id]).truncate() * axis;
                }
                j[start] = U::X;
                j[start + 1] = U::Y;
                j[start + 2] = q.truncate() * axis;
                for (r, a) in [V::X, V::Y, V::Z].into_iter().enumerate() {
                    j[start + 3 + r] = a.cross(q).truncate() * axis
                }
                for a in 0..dim {
                    if j[a] == U::ZERO {
                        continue;
                    }
                    rhs[a] += w * j[a].dot(res);
                    for b in 0..=a {
                        normal[a * dim + b] += w * j[a].dot(j[b])
                    }
                }
            }
        }
        err.sort_by(f64::total_cmp);
        errors.push(err[err.len() / 2]);
        if iter == 16 {
            break;
        }
        for a in 0..dim {
            for b in 0..a {
                normal[b * dim + a] = normal[a * dim + b]
            }
            normal[a * dim + a] += 1e-4;
            if a < count {
                let prior = 60. * views.len() as f64;
                normal[a * dim + a] += prior;
                rhs[a] -= prior * coeff[a];
            }
        }
        let step = solve(normal, rhs)?;
        for b in 0..count {
            coeff[b] = (coeff[b] + step[b]).clamp(-2.5, 2.5)
        }
        for (i, v) in views.iter_mut().enumerate() {
            let s = &step[count + 6 * i..];
            v.shift += U::new(s[0], s[1]);
            v.scale *= 1. + s[2].clamp(-0.4, 0.4);
            v.rot =
                DQuat::from_scaled_axis(V::new(s[3], s[4], s[5]).clamp_length_max(0.35)) * v.rot;
        }
    }
    println!(
        "held-out median {:.2} -> {:.2} px (448 ROI)",
        errors[4], errors[16]
    );
    Ok((coeff, errors))
}

pub fn run(models: &Path, src: &Path, out: &Path) -> Result<()> {
    let timer = std::time::Instant::now();
    fs::create_dir_all(out)?;
    let mut views = if src.is_file() {
        vec![View::from_photo(models, src, None)?]
    } else {
        vec![
            View::from_photo(
                models,
                &src.join("AI-Yan.png"),
                Some(&src.join("reconstruction/measurements.npz")),
            )?,
            View::from_photo(
                models,
                &src.join("reconstruction/skin.png"),
                Some(&src.join("reconstruction/skin.npz")),
            )?,
        ]
    };
    let config: Value = serde_json::from_slice(&fs::read(models.join("glr.json"))?)?;
    let idx: Vec<usize> = serde_json::from_value(
        config["signatures"][0]["tasks"][0]["landmarks"]["landmark_indices"].clone(),
    )?;
    let file = models.join("head.npz");
    let mean = vectors(&file, "template_vertex_positions")?;
    let basis = vectors(&file, "vertex_identity_basis")?;
    if idx.len() != 729 || idx.iter().any(|i| *i >= N) || mean.len() != N || basis.len() != K * N {
        return Err("expected GNM Head v4".into());
    }
    let (coeff, errors) = optimize(&mean, &basis, &idx, &mut views)?;
    let model = apply_basis(&mean, &basis, &coeff);
    let mut points = vec![];
    let mut modes = vec![vec![]; K];
    let refs = fs::read_to_string(models.join("head_sparse_68.txt"))?;
    for line in refs.lines() {
        let vals: Vec<_> = line
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<std::result::Result<_, _>>()?;
        if vals.len() != 6
            || vals
                .iter()
                .step_by(2)
                .any(|i| !i.is_finite() || *i < 0. || *i >= N as f64)
        {
            return Err("bad GNM landmark row".into());
        }
        let mut p = V::ZERO;
        for pair in vals.chunks_exact(2) {
            p += model[pair[0] as usize] * pair[1]
        }
        points.push(p);
        for (k, mode) in modes.iter_mut().enumerate() {
            let delta: V = vals
                .chunks_exact(2)
                .map(|pair| basis[k * N + pair[0] as usize] * pair[1])
                .sum();
            mode.push(delta);
        }
    }
    if points.len() != 68 {
        return Err("need 68 anchors".into());
    }
    let center = (points[36] + points[39] + points[42] + points[45]) * 0.25;
    let scale = 128. / (points[45] + points[42] - points[39] - points[36]).length();
    let aligned = |p: V| (p - center) * scale + V::new(0., 2., 86.);
    let anchors: Vec<_> = points
        .iter()
        .map(|&p| aligned(p).to_array().map(|x| (x * 100.).round() / 100.))
        .collect();
    fs::write(
        out.join("shape.json"),
        serde_json::to_vec(&json!({"format":"gnm68-mm-v1","points":anchors}))?,
    )?;
    // Project a change in lower-face breadth back through the learned
    // covariance. This shifts the entire face, rather than scaling the jaw.
    let unit = |ps: &[V]| {
        let eye = (ps[36] + ps[39] + ps[42] + ps[45]) * 0.25;
        let s = 128. / (ps[45] + ps[42] - ps[39] - ps[36]).length();
        ps.iter()
            .map(|p| (*p - eye) * s + V::new(0., 2., 86.))
            .collect::<Vec<_>>()
    };
    let aspect = |ps: &[V]| (ps[13].x - ps[3].x + ps[12].x - ps[4].x) * 0.5 + ps[8].y * 0.55;
    let mode_steps: Vec<Vec<V>> = modes
        .iter()
        .map(|mode| {
            let changed: Vec<V> = points.iter().zip(mode).map(|(p, m)| *p + *m).collect();
            unit(&changed)
        })
        .collect();
    let center_shape = unit(&points);
    let grad: Vec<f64> = mode_steps
        .iter()
        .map(|p| aspect(p) - aspect(&center_shape))
        .collect();
    let len = grad.iter().map(|d| d * d).sum::<f64>().sqrt();
    if len < 1e-8 {
        return Err("no usable shape variance".into());
    }
    for (file, amount) in [("broad.json", 1.65), ("slim.json", -1.35)] {
        let mut ps = points.clone();
        for (m, slope) in modes.iter().zip(&grad) {
            for (p, v) in ps.iter_mut().zip(m) {
                *p += *v * (amount * slope / len)
            }
        }
        let rows: Vec<_> = unit(&ps)
            .iter()
            .map(|p| p.to_array().map(|x| (x * 100.).round() / 100.))
            .collect();
        fs::write(
            out.join(file),
            serde_json::to_vec(&json!({"format":"gnm68-mm-v1","points":rows}))?,
        )?;
    }
    let mut obj = std::io::BufWriter::new(fs::File::create(out.join("gnm.obj"))?);
    for p in model {
        let [x, y, z] = aligned(p).to_array();
        writeln!(obj, "v {x:.4} {y:.4} {z:.4}")?
    }
    let tris = tensor(&file, "triangles", "<i4")?;
    let id = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap()) + 1;
    for f in tris.chunks_exact(12) {
        writeln!(obj, "f {} {} {}", id(f), id(&f[4..]), id(&f[8..]))?
    }
    obj.flush()?;
    let elapsed = timer.elapsed().as_secs_f64();
    fs::write(
        out.join("fit.json"),
        serde_json::to_vec_pretty(
            &json!({"seconds":elapsed,"coefficients":coeff,"holdout_448px":[errors[4],errors[16]],"observations_per_view":729,"views":views.len()}),
        )?,
    )?;
    println!("GNM fit and OBJ export: {elapsed:.3} s");
    Ok(())
}
