//! Free/open cloth and paper grids. SI units, Z up. Input samples are at
//! presentation times. Moving anchors, colliders and wind interpolate per substep.
use crate::tissue::Link;
use glam::DVec3 as V;
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

struct Bend {
    ids: [usize; 3],
    // Signed curvature in the local material frame, transported once per step.
    rest: V,
    target: V,
    lambda: V,
    alpha: f64,
}
impl Bend {
    fn project(&mut self, x: &mut [V], w: &[f64]) {
        let [i, j, k] = self.ids;
        let error = x[i] - 2. * x[j] + x[k] - self.target;
        let dl = (-error - self.alpha * self.lambda) / (w[i] + 4. * w[j] + w[k] + self.alpha);
        self.lambda += dl;
        x[i] += w[i] * dl;
        x[j] -= 2. * w[j] * dl;
        x[k] += w[k] * dl;
    }
}
fn axes(x: &[V], i: usize, cols: usize) -> glam::DMat3 {
    let a = if i % cols == 0 { i } else { i - 1 };
    let b = if i % cols == cols - 1 { i } else { i + 1 };
    let c = if i < cols { i } else { i - cols };
    let d = if i + cols >= x.len() { i } else { i + cols };
    let u = (x[b] - x[a]).normalize_or_zero();
    let n = u.cross(x[d] - x[c]).normalize_or_zero();
    glam::DMat3::from_cols(u, n.cross(u), n)
}
fn vectors(reader: &mut impl Read, n: usize) -> Result<Vec<V>, String> {
    let mut data = vec![[0f64; 3]; n];
    reader
        .read_exact(bytemuck::cast_slice_mut(&mut data))
        .map_err(|e| e.to_string())?;
    if data.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Non-finite sheet input".into());
    }
    Ok(data.into_iter().map(V::from_array).collect())
}
struct Controls {
    wind: Vec<V>,
    pins: Vec<V>,
    ends: Vec<V>,
}

// World-space Fourier modes. Evaluate at the *moving* particle, not its
// initial UV position. The uniform wind is still interpolated from Controls.
struct Wave {
    k: V,
    omega: f64,
    phase: f64,
    amplitude: V,
}

fn read_modes(h: &Value) -> Result<Vec<Wave>, String> {
    let Some(raw) = h.get("wind_modes") else {
        return Ok(Vec::new());
    };
    let values: Vec<[f64; 8]> = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    if values.len() > 64 || !values.iter().flatten().all(|v| v.is_finite()) {
        return Err("Invalid wind modes".into());
    }
    Ok(values
        .into_iter()
        .map(|a| Wave {
            k: V::from_slice(&a[..3]),
            omega: a[3],
            phase: a[4],
            amplitude: V::from_slice(&a[5..]),
        })
        .collect())
}

// Reduced-order, two-sided thin sheet model. The extra normal load at
// grazing incidence decays as flow separates. Attachment relaxes more
// slowly than separation, so a quick reversal has a different load history.
fn pressure_speed(attachment: &mut f64, normal: f64, speed: f64, threshold: f64, dt: f64) -> f64 {
    let sine = (normal.abs() / speed.max(1e-10)).min(1.);
    let u = ((sine - threshold + 0.09) / 0.18).clamp(0., 1.);
    let equilibrium = 1. - u * u * (3. - 2. * u);
    let tau = if equilibrium < *attachment {
        0.022
    } else {
        0.068
    };
    *attachment += (equilibrium - *attachment) * (1. - (-dt / tau).exp());
    normal.abs() + 2.25 * *attachment * speed * (1. - sine * sine)
}
fn contact(p: &mut V, old: V, n: V, depth: f64, mu: f64) {
    if depth <= 0. {
        return;
    }
    *p += depth * n;
    let delta = *p - old;
    let slide = delta - n.dot(delta) * n;
    *p -= slide.clamp_length_max(mu * depth);
}
pub fn run() -> Result<(), String> {
    solve(io::stdin().lock(), io::BufWriter::new(io::stdout().lock()))
}
pub(crate) fn solve(mut input: impl BufRead, mut out: impl Write) -> Result<(), String> {
    let mut line = String::new();
    input
        .by_ref()
        .take(4 << 20)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let h: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    let count = |key: &str, min, max| {
        h[key]
            .as_u64()
            .filter(|&x| x >= min && x <= max)
            .map(|x| x as usize)
            .ok_or_else(|| format!("Invalid {key}"))
    };
    let scalar = |key: &str, min: f64| {
        h[key]
            .as_f64()
            .filter(|&x| x.is_finite() && x >= min)
            .ok_or_else(|| format!("Invalid {key}"))
    };
    let rows = count("rows", 2, 2048)?;
    let cols = count("cols", 2, 2048)?;
    let n = rows * cols;
    let frames = count("frames", 2, 36000)?;
    let sub = count("substeps", 1, 128)?;
    let iters = count("iterations", 1, 64)?;
    if n > 250000 || n * frames > 30000000 {
        return Err("Sheet cache too large".into());
    }
    let dt = 1. / (scalar("fps", 1.)? * sub as f64);
    let rho = scalar("density", 1e-5)?;
    let drag = scalar("drag", 0.)?;
    let skin = scalar("tangential_drag", 0.)?;
    let modes = read_modes(&h)?;
    let stall = if h.get("stall_angle_deg").is_some() {
        let angle = scalar("stall_angle_deg", 1.)?;
        if angle > 80. {
            return Err("Invalid stall angle".into());
        }
        Some(angle.to_radians().sin())
    } else {
        None
    };
    let mut attached = vec![0.; n];
    let gravity = scalar("gravity", 0.)?;
    let decay = (-dt * scalar("damping", 0.)?).exp();
    let floor = scalar("floor", f64::MIN)?;
    let mu = scalar("friction", 0.)?;
    let stretch = 1. / (dt * dt * scalar("stretch", 1e-9)?);
    let shear = 1. / (dt * dt * scalar("shear", 1e-9)?);
    let bend = 1. / (dt * dt * scalar("bend", 1e-9)?);
    // A pressed fold yields across its line, not along it. Store one
    // multiplier per grid line so a hinge leaves in-plane links unchanged.
    let stiffness = |key: &str, size: usize| -> Result<Vec<f64>, String> {
        match h.get(key) {
            None => Ok(vec![1.; size]),
            Some(values) => {
                let factors: Vec<f64> =
                    serde_json::from_value(values.clone()).map_err(|e| e.to_string())?;
                if factors.len() != size || factors.iter().any(|&x| !(1e-5..=1e5).contains(&x)) {
                    return Err(format!("Invalid {key}"));
                }
                Ok(factors)
            }
        }
    };
    let row_bend = stiffness("row_bend", rows)?;
    let column_bend = stiffness("column_bend", cols)?;
    let pins: Vec<usize> = serde_json::from_value(h["pins"].clone()).map_err(|e| e.to_string())?;
    let radii: Vec<f64> = serde_json::from_value(h["radii"].clone()).map_err(|e| e.to_string())?;
    if pins.iter().any(|&p| p >= n)
        || pins.len() > n
        || radii.len() > 128
        || radii.iter().any(|&r| r <= 0. || !r.is_finite())
    {
        return Err("Invalid anchors or capsules".into());
    }
    let mut x = vectors(&mut input, n)?;
    let mut v = vectors(&mut input, n)?;
    let mut mass = vec![0.; n];
    let mut edges = vec![];
    let mut bends = vec![];
    for i in 0..n {
        let r = i / cols;
        let c = i % cols;
        if r + 1 < rows && c + 1 < cols {
            let area = (x[i + cols + 1] - x[i])
                .cross(x[i + cols] - x[i + 1])
                .length()
                * 0.5;
            if area < 1e-12 {
                return Err("Degenerate grid cell".into());
            }
            for j in [i, i + 1, i + cols, i + 1 + cols] {
                mass[j] += rho * area * 0.25;
            }
            for (a, b) in [(i, i + cols + 1), (i + 1, i + cols)] {
                edges.push(Link::new(a, b, x[a].distance(x[b]), shear))
            }
        }
        for (s, j, end) in [(1, c, cols), (cols, r, rows)] {
            if j + 1 < end {
                edges.push(Link::new(i, i + s, x[i].distance(x[i + s]), stretch))
            }
            if j > 0 && j + 1 < end {
                let rest = axes(&x, i, cols).transpose() * (x[i - s] - 2. * x[i] + x[i + s]);
                bends.push(Bend {
                    ids: [i - s, i, i + s],
                    rest,
                    target: V::ZERO,
                    lambda: V::ZERO,
                    alpha: bend / if s == 1 { column_bend[c] } else { row_bend[r] },
                })
            }
        }
    }
    if h["initial_pose"].as_bool().unwrap_or(false) {
        x = vectors(&mut input, n)?;
    }
    let mut w: Vec<f64> = mass.iter().map(|m| 1. / m).collect();
    for &i in &pins {
        w[i] = 0.;
    }
    let read_pose = |rd: &mut dyn Read| -> Result<Controls, String> {
        let mut src = rd;
        Ok(Controls {
            wind: vectors(&mut src, n)?,
            pins: vectors(&mut src, pins.len())?,
            ends: vectors(&mut src, 2 * radii.len())?,
        })
    };
    let mut prev = read_pose(&mut input)?;
    for (&i, &p) in pins.iter().zip(&prev.pins) {
        x[i] = p;
    }
    let mut old = x.clone();
    let mut normals = vec![V::ZERO; n];
    let mut ends = prev.ends.clone();
    let mut data = vec![[0.; 3]; n];
    for frame in 0..frames {
        if frame != 0 {
            let cur = read_pose(&mut input)?;
            for step in 1..=sub {
                let f = step as f64 / sub as f64;
                old.copy_from_slice(&x);
                for b in &mut bends {
                    b.target = axes(&old, b.ids[1], cols) * b.rest;
                    b.lambda = V::ZERO;
                }
                for l in &mut edges {
                    l.reset()
                }
                for i in 0..n {
                    normals[i] = axes(&old, i, cols).z_axis;
                }
                let time = ((frame - 1) * sub + step - 1) as f64 * dt;
                for i in 0..n {
                    let dir = normals[i];
                    let mut rel = prev.wind[i].lerp(cur.wind[i], f) - v[i];
                    for wave in &modes {
                        let phase = wave.k.dot(old[i]) - wave.omega * time + wave.phase;
                        rel += wave.amplitude * phase.sin();
                    }
                    let speed = dir.dot(rel);
                    let tangent = rel - speed * dir;
                    // Implicit quadratic drag along the normal and tangent. The
                    // impulse cannot accelerate the material past the air speed.
                    let load = match stall {
                        Some(a) => pressure_speed(&mut attached[i], speed, rel.length(), a, dt),
                        None => speed.abs(),
                    };
                    let normal = dt * drag * load / rho;
                    let slip = dt * skin * tangent.length() / rho;
                    v[i] = decay * v[i] - V::Z * (dt * gravity)
                        + dir * (speed * normal / (1. + normal))
                        + tangent * (slip / (1. + slip));
                    x[i] += v[i] * dt;
                }
                for (j, &i) in pins.iter().enumerate() {
                    x[i] = prev.pins[j].lerp(cur.pins[j], f)
                }
                for (i, p) in ends.iter_mut().enumerate() {
                    *p = prev.ends[i].lerp(cur.ends[i], f)
                }
                for it in 0..iters {
                    if (it + step) % 2 == 0 {
                        for b in &mut bends {
                            b.project(&mut x, &w)
                        }
                        for e in &mut edges {
                            e.project(&mut x, &w)
                        }
                    } else {
                        for b in bends.iter_mut().rev() {
                            b.project(&mut x, &w)
                        }
                        for e in edges.iter_mut().rev() {
                            e.project(&mut x, &w)
                        }
                    }
                    for i in 0..n {
                        if w[i] == 0. {
                            continue;
                        }
                        for (k, &radius) in radii.iter().enumerate() {
                            let a = ends[2 * k];
                            let d = ends[2 * k + 1] - a;
                            let t =
                                ((x[i] - a).dot(d) / d.length_squared().max(1e-18)).clamp(0., 1.);
                            let q = x[i] - (a + t * d);
                            if q.length_squared() < radius * radius {
                                let dir = q.try_normalize().unwrap_or(V::Y);
                                x[i] += (radius - q.length()) * dir;
                            }
                        }
                        let depth = floor - x[i].z;
                        contact(&mut x[i], old[i], V::Z, depth, mu);
                    }
                }
                for i in 0..n {
                    v[i] = (x[i] - old[i]) / dt;
                }
            }
            prev = cur;
        }
        for (slot, p) in data.iter_mut().zip(&x) {
            if !p.is_finite() {
                return Err("Diverged sheet".into());
            }
            *slot = p.to_array();
        }
        out.write_all(bytemuck::cast_slice(&data))
            .map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}
