//! Sewn upholstery and relief turning. Build directly in metres (Z up).
use super::{number, require, vec3, vector, Mesh, Result, Value, Vec3, PI, TAU};
use glam::{EulerRot, Quat};

fn count(s: &Value, k: &str, default: u32, lo: u32, hi: u32) -> Result<u32> {
    let n = s
        .get(k)
        .map_or(Some(default as u64), Value::as_u64)
        .ok_or("Expected integer")?;
    if n < lo.into() || n > hi.into() {
        return Err(format!("Invalid {k}"));
    }
    Ok(n as u32)
}

pub fn dimensions(s: &Value) -> Result<[u32; 2]> {
    if s["type"] == "turned" {
        let n = count(s, "resolution", 256, 32, 2048)?;
        let m = s["profile_m"]
            .as_array()
            .filter(|x| (3..=2048).contains(&x.len()))
            .ok_or("Invalid radial section")?
            .len();
        if n % 4 != 0 {
            return Err("Use a multiple of four for a turned section".into());
        }
        return Ok([n, m as u32]);
    }
    let n = count(s, "resolution", 32, 8, 128)? * 4;
    match s["type"].as_str() {
        Some("upholstery") => Ok([n, 67]),
        Some("welt") => Ok([n, 12]),
        Some("stitch") => Ok([count(s, "stitches", 320, 12, 2048)?, 48]),
        _ => Err("Unknown craft geometry".into()),
    }
}

fn rot(s: &Value) -> Result<Quat> {
    let a = if s.get("tilt_deg").is_some() {
        vector(s, "tilt_deg")?
    } else {
        Vec3::ZERO
    };
    Ok(Quat::from_euler(
        EulerRot::ZYX,
        a.z.to_radians(),
        a.y.to_radians(),
        a.x.to_radians(),
    ))
}

// Closed profile in r,z,amplitude order. Each station controls the depth of
// its own channels, including a completely smooth inside wall and rim.
pub fn turned(s: &Value, n: usize) -> Result<Mesh> {
    lathe(s, n, None)
}
fn lathe(s: &Value, n: usize, output: Option<&mut Surface>) -> Result<Mesh> {
    require(
        s,
        &[
            "type",
            "center_m",
            "material",
            "profile_m",
            "flutes",
            "lean_m",
            "resolution",
            "tilt_deg",
            "throw_m",
        ],
    )?;
    let c = vector(s, "center_m")?;
    let quat = rot(s)?;
    let flutes = count(s, "flutes", 0, 0, (n / 5) as u32)?;
    let wobble = number(s, "throw_m", 0., 0., 0.005)?;
    let rows = s["profile_m"].as_array().ok_or("Expected profile")?;
    let profile = rows
        .iter()
        .map(|v| vector(v, ""))
        .collect::<Result<Vec<_>>>()?;
    let m = profile.len();
    let mut uv = vec![0.];
    let mut area = 0.;
    for j in 0..m {
        let p = profile[j];
        let q = profile[(j + 1) % m];
        if p.x <= p.z + wobble || p.z < 0. || (p.x == q.x && p.y == q.y) {
            return Err("Invalid radius or repeated station".into());
        }
        area += p.x * q.y - p.y * q.x;
        uv.push(uv[j] + (p.x - q.x).hypot(p.y - q.y));
    }
    if area <= 0. {
        return Err("Counterclockwise radial section required".into());
    }
    // Offset the axis while keeping the end cuts in parallel planes. Unlike
    // rotating the whole part, this seats an angled leg flush against the floor.
    let lean = if s.get("lean_m").is_some() {
        vector(s, "lean_m")?
    } else {
        Vec3::ZERO
    };
    let bottom = profile.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let top = profile
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    if lean.z != 0. || top <= bottom {
        return Err("Use a horizontal lean_m and a nonzero section height".into());
    }
    if let Some(surface) = output {
        use rayon::prelude::*;
        // The trigonometric functions stay on the CPU so the audited contour
        // is independent of vendor approximations to sin/cos/pow.
        let angles: Vec<_> = (0..n)
            .map(|i| {
                let a = TAU * i as f32 / n as f32;
                (
                    a,
                    (0.5 - 0.5 * (a * flutes as f32).cos()).powf(1.6),
                    a.cos(),
                    a.sin(),
                )
            })
            .collect();
        surface.data.resize(n * m * 6, 0.);
        surface
            .data
            .par_chunks_exact_mut(n * 6)
            .enumerate()
            .for_each(|(j, row)| {
                let p = profile[j];
                let shift = lean * ((p.y - bottom) / (top - bottom));
                for (dst, &(a, f, x, y)) in row.chunks_exact_mut(6).zip(&angles) {
                    let r = p.x - p.z * f
                        + wobble
                            * (0.63 * (3. * a + 17. * p.y).sin()
                                + 0.37 * (7. * a - 20. * p.y).sin());
                    dst.copy_from_slice(&[r, x, y, p.y, shift.x, shift.y]);
                }
            });
        surface.data.extend(uv.iter().map(|d| *d / uv[m]));
        surface.n = n;
        surface.rows = m + 1;
        surface.center = c;
        surface.q = quat;
        return Ok(Mesh::new(0));
    }
    let point = |i: usize, j: usize| {
        let p = profile[j % m];
        let a = TAU * (i % n) as f32 / n as f32;
        let f = (0.5 - 0.5 * (a * flutes as f32).cos()).powf(1.6);
        let r = p.x - p.z * f
            + wobble * (0.63 * (3. * a + 17. * p.y).sin() + 0.37 * (7. * a - 20. * p.y).sin());
        vec3(r * a.cos(), r * a.sin(), p.y) + lean * ((p.y - bottom) / (top - bottom))
    };
    let mut mesh = Mesh::new((n + 1) * (m + 1));
    for j in 0..=m {
        for i in 0..=n {
            let p = point(i, j);
            let u = (point(i + 1, j) - point(i + n - 1, j)).normalize();
            let v = (point(i, j + 1) - p).normalize() + (p - point(i, j + m - 1)).normalize();
            let normal = u.cross(v).normalize();
            mesh.vertex(
                c + quat * p,
                quat * normal,
                quat * u,
                [i as f32 / n as f32, uv[j] / uv[m]],
            )?;
        }
        if j > 0 {
            mesh.join(((j - 1) * (n + 1)) as u32, n as u32);
        }
    }
    Ok(mesh)
}

struct Pad {
    a: f32,
    b: f32,
    h: f32,
    corner: f32,
    roll: f32,
    crown: f32,
    c: Vec3,
    q: Quat,
    fold: f32,
    press: Vec3,
    seed: f32,
    tile: f32,
}
impl Pad {
    fn read(s: &Value) -> Result<Self> {
        require(
            s,
            &[
                "type",
                "material",
                "center_m",
                "size_m",
                "corner_m",
                "roll_m",
                "crown_m",
                "fold_m",
                "press_m",
                "phase",
                "resolution",
                "tilt_deg",
                "tile_m",
                "thread_m",
                "stitches",
                "face",
            ],
        )?;
        let d = vector(s, "size_m")? * 0.5;
        if d.min_element() < 0.001 {
            return Err("Pad needs positive dimensions".into());
        }
        let corner = number(s, "corner_m", 0., 0.0001, d.x.min(d.y) * 0.98)?;
        let crown = number(s, "crown_m", 0., 0., d.z * 0.68)?;
        let roll = number(s, "roll_m", 0., 0.00005, (d.z - crown).min(corner) * 0.96)?;
        let press = if s.get("press_m").is_some() {
            vector(s, "press_m")?
        } else {
            Vec3::ZERO
        };
        if press.z < 0.
            || press.z > d.z * 0.35
            || press.x.abs() >= d.x - roll
            || press.y.abs() >= d.y - roll
        {
            return Err("Compression must be shallow and inside the face".into());
        }
        Ok(Self {
            a: d.x,
            b: d.y,
            h: d.z,
            corner,
            roll,
            crown,
            c: vector(s, "center_m")?,
            q: rot(s)?,
            fold: number(s, "fold_m", 0., 0., roll * 0.18)?,
            press,
            seed: number(s, "phase", 0., -1e4, 1e4)?,
            tile: number(s, "tile_m", 0.21, 0.001, 100.)?,
        })
    }
    fn perimeter(&self, r: f32) -> f32 {
        4. * (self.a + self.b - 2. * self.corner) + TAU * r
    }
    // Arc length on a rectangular welt, counterclockwise from the front left.
    fn edge(&self, u: f32, inset: f32) -> (Vec3, Vec3) {
        let x = self.a - self.corner;
        let y = self.b - self.corner;
        let r = self.corner - inset;
        let mut d = u.rem_euclid(1.) * self.perimeter(r);
        let mut start = vec3(-x, -y, 0.);
        for (len, tan) in [
            (2. * x, Vec3::X),
            (2. * y, Vec3::Y),
            (2. * x, -Vec3::X),
            (2. * y, -Vec3::Y),
        ] {
            let normal = tan.cross(Vec3::Z);
            if d <= len {
                return (start + normal * r + tan * d, normal);
            }
            d -= len;
            start += tan * len;
            if d <= PI * 0.5 * r + 1e-6 {
                let (st, ct) = (d / r).sin_cos();
                let radial = normal * ct + tan * st;
                return (start + radial * r, radial);
            }
            d -= PI * 0.5 * r;
        }
        (vec3(-x, -y - r, 0.), -Vec3::Y)
    }
    fn pinch(&self, u: f32, t: f32) -> f32 {
        let phase = self.seed + TAU * u.rem_euclid(1.);
        let wave = (11. * phase + (5. * phase).sin() * 1.1 + 1.7 * t).sin();
        let fine = (33. * phase + 1.6 * (8. * phase).cos() - 3.8 * t).sin();
        let modulation = 0.58 + 0.42 * (5. * phase).cos();
        self.fold * modulation * (0.48 * wave + 0.13 * fine - 0.86 * (-4.8 * wave * wave).exp())
    }
    // Local X, Y and depression. Fade to zero at the rolled edge, so the
    // same trim path fits both unloaded and compressed cushions.
    fn indentation(&self, p: Vec3, sign: f32, shape: f32) -> f32 {
        if sign < 0. || self.press.z == 0. {
            return 0.;
        }
        let x = (p.x - self.press.x) / (self.a * 0.49);
        let y = (p.y - self.press.y) / (self.b * 0.29);
        self.press.z * (-x * x - y * y).exp() * shape
    }
    fn point(&self, u: f32, row: usize) -> Vec3 {
        // Side wall, rounded edge, and compressible central face. The two
        // face charts contract to distinct centres joined with triangle fans.
        let sign = if row < 32 { -1. } else { 1. };
        let j = row.abs_diff(32);
        let flat = self.h - self.crown - self.roll;
        if j <= 5 {
            let t = j as f32 / 5.;
            let (p, out) = self.edge(u, 0.);
            return p + out * (self.pinch(u, t * sign) * t * t) + Vec3::Z * sign * t * flat;
        }
        if j <= 14 {
            let angle = (j - 5) as f32 * PI / 18.;
            let (p, out) = self.edge(u, 0.);
            let (v, k) = angle.sin_cos();
            return p
                + out * (self.roll * (k - 1.))
                + Vec3::Z * sign * (flat + self.roll * v)
                + (out * k + Vec3::Z * sign * v) * self.pinch(u, sign);
        }
        let t = (j - 14) as f32 / 19.;
        let s = 1. - t;
        let (p, out) = self.edge(u, 0.);
        let p = (p - out * self.roll) * s;
        let x = p.x / (self.a - self.roll);
        let y = p.y / (self.b - self.roll);
        let shape = ((1. - x * x) * (1. - y * y)).max(0.);
        let tuft = self.crown * shape - self.indentation(p, sign, shape);
        let crease = self.pinch(u, sign * (1. + 2. * t)) * (-7. * t).exp();
        let ripple = self.fold
            * shape
            * (0.5 * (7. * x + 2. * y + self.seed).sin() + 0.3 * (9. * y - x).cos());
        p + Vec3::Z * sign * (self.h - self.crown + tuft + crease + ripple)
    }
    fn body(&self, n: usize) -> Result<Mesh> {
        // Split vertices, never triangles, at a chart boundary. This prevents
        // an entire tile of woven material from collapsing into one edge row.
        let mut mesh = Mesh::new(67 * (n + 1) + 2);
        let du = 0.92 / n as f32;
        for (start, end, face) in [(0usize, 22, true), (22, 42, false), (42, 64, true)] {
            for j in start..=end {
                for i in 0..=n {
                    let u = (i % n) as f32 / n as f32;
                    let p = self.point(u, j);
                    let tangent = (self.point(u + du, j) - self.point(u - du, j)).normalize();
                    let grad = self.point(u, (j + 1).min(64)) - self.point(u, j.saturating_sub(1));
                    let normal = tangent.cross(grad).normalize();
                    let (uv, t) = if face {
                        let x = Vec3::X;
                        (
                            [
                                p.x / self.tile,
                                p.y / self.tile * if j < 32 { -1. } else { 1. },
                            ],
                            (x - normal * normal.x).normalize(),
                        )
                    } else {
                        (
                            [
                                i as f32 / n as f32 * self.perimeter(self.corner) / self.tile,
                                p.z / self.tile,
                            ],
                            tangent,
                        )
                    };
                    mesh.vertex(self.c + self.q * p, self.q * normal, self.q * t, uv)?;
                }
                if j > start {
                    mesh.join((mesh.pos.len() - 2 * (n + 1)) as u32, n as u32);
                }
            }
        }
        self.cap(&mut mesh, n)?;
        Ok(mesh)
    }
    fn cap(&self, mesh: &mut Mesh, n: usize) -> Result<()> {
        for bottom in [true, false] {
            let sign = if bottom { -1. } else { 1. };
            let start = if bottom { 0 } else { 66 * (n + 1) } as u32;
            let tip = mesh.pos.len() as u32;
            let offset = self.fold * (0.5 * self.seed.sin() + 0.3);
            mesh.vertex(
                self.c
                    + self.q
                        * Vec3::Z
                        * sign
                        * (self.h + offset - self.indentation(Vec3::ZERO, sign, 1.)),
                self.q * Vec3::Z * sign,
                self.q * Vec3::X,
                [0., 0.],
            )?;
            for i in start..start + n as u32 {
                mesh.index.extend(if bottom {
                    [tip, i + 1, i]
                } else {
                    [tip, i, i + 1]
                });
            }
        }
        Ok(())
    }

    fn thread(&self, s: &Value, n: usize, stitch: bool) -> Result<Mesh> {
        self.sweep(s, n, stitch, None)
    }
    fn sweep(
        &self,
        s: &Value,
        n: usize,
        stitch: bool,
        mut output: Option<&mut Surface>,
    ) -> Result<Mesh> {
        let radius = number(s, "thread_m", 0.0025, 0.00008, self.roll * 0.46)?;
        let face = number(s, "face", 1., -1., 1.)?;
        if face.abs() != 1. {
            return Err("face must be 1 or -1".into());
        }
        let mut mesh = Mesh::new(if output.is_some() {
            0
        } else if stitch {
            n * 49
        } else {
            (n + 1) * 11
        });
        let (sn, cs) = if stitch {
            (PI * 0.435).sin_cos()
        } else {
            (PI * 0.26).sin_cos()
        };
        let locate = |u: f32| {
            let (p, out) = self.edge(u, 0.);
            let distance = self.roll + self.pinch(u, face) + radius * 0.48;
            let center = p
                + out * (cs * distance - self.roll)
                + Vec3::Z * face * (self.h - self.crown - self.roll + sn * distance);
            (center, out)
        };
        // A stitch line has a smaller corner radius than the pad. Space the
        // needles by distance along the actual folded seam, not the boundary.
        let mut arc = vec![0.0];
        let samples = n * 6;
        if stitch {
            let mut prev = locate(0.).0;
            for i in 1..=samples {
                let p = locate(i as f32 / samples as f32).0;
                arc.push(arc[i - 1] + p.distance(prev));
                prev = p;
            }
        }
        let k = if stitch { 6u32 } else { 10u32 };
        let segments = if stitch { n } else { 1 };
        let steps = if stitch { 6 } else { n };
        if let Some(s) = output.as_deref_mut() {
            s.kind = if stitch { 3 } else { 2 };
            s.n = k as usize;
            s.rows = steps + 1;
            s.groups = segments;
            s.center = self.c;
            s.q = self.q;
            s.data.push(radius);
            for i in 0..=k {
                let (si, co) = (TAU * (i % k) as f32 / k as f32).sin_cos();
                s.data.extend([si, co, i as f32 / k as f32]);
            }
        }
        for slot in 0..segments {
            let first = mesh.pos.len() as u32;
            for j in 0..=steps {
                let t = j as f32 / steps as f32;
                let u = if stitch {
                    let s = (slot as f32 + 0.043 + 0.914 * t) * arc[samples] / n as f32;
                    let j = arc.partition_point(|&d| d < s).clamp(1, samples);
                    let f = (s - arc[j - 1]) / (arc[j] - arc[j - 1]).max(1e-9);
                    ((j - 1) as f32 + f) / samples as f32
                } else {
                    t
                };
                let (mut p, out) = locate(u);

                if stitch {
                    p += (out * cs + Vec3::Z * face * sn)
                        * (0.11 - 1.82 * (2.0 * t - 1.).powi(4))
                        * radius;
                }
                if let Some(dst) = output.as_deref_mut() {
                    dst.data.extend(p.to_array());
                    dst.data.extend(out.to_array());
                    dst.data.push(if stitch {
                        t
                    } else {
                        t * (self.perimeter(self.corner) / (TAU * radius))
                            .round()
                            .max(1.)
                    });
                    continue;
                }
                for i in 0..=k {
                    let (si, co) = (TAU * (i % k) as f32 / k as f32).sin_cos();
                    let norm = out * co - Vec3::Z * si;
                    let tan = -out * si - Vec3::Z * co;
                    mesh.vertex(
                        self.c + self.q * (p + norm * radius),
                        self.q * norm,
                        self.q * tan,
                        // Keep a whole number of fabric repeats around the closed cord.
                        [
                            i as f32 / k as f32,
                            if stitch {
                                t
                            } else {
                                t * (self.perimeter(self.corner) / (TAU * radius))
                                    .round()
                                    .max(1.)
                            },
                        ],
                    )?;
                }
                if j > 0 {
                    mesh.join(first + (j as u32 - 1) * (k + 1), k);
                }
            }
            if stitch && output.is_none() {
                for end in [false, true] {
                    let b = if end {
                        first + steps as u32 * (k + 1)
                    } else {
                        first
                    };
                    for i in 1..k - 1 {
                        mesh.index.extend(if end {
                            [b, b + i, b + i + 1]
                        } else {
                            [b, b + i + 1, b + i]
                        });
                    }
                }
            }
        }
        Ok(mesh)
    }
}

// Control samples only. The compute pass creates the indexed triangles,
// normals, tangents and texture charts for each complete patch.
#[derive(Default)]
pub(crate) struct Surface {
    pub kind: usize,
    pub n: usize,
    pub rows: usize,
    pub groups: usize,
    pub data: Vec<f32>,
    center: Vec3,
    q: Quat,
    pad: Option<Pad>,
}
impl Surface {
    pub fn vertices(&self) -> usize {
        (self.n + 1) * self.rows * self.groups
    }
    pub fn indices(&self) -> usize {
        let bands = if self.kind == 1 { 64 } else { self.rows - 1 };
        (bands * self.n * 6 + if self.kind == 3 { 6 * (self.n - 2) } else { 0 }) * self.groups
    }
    pub fn assemble(&self, vertices: &[f32], idx: &[u32]) -> Result<Mesh> {
        let mut mesh = Mesh::new(self.vertices() + 2);
        for v in vertices.chunks_exact(11) {
            let get = |i: usize| vec3(v[i], v[i + 1], v[i + 2]);
            if !v[9].is_finite() || !v[10].is_finite() {
                return Err("Nonfinite GPU UV".into());
            }
            mesh.vertex(
                self.center + self.q * get(0),
                self.q * get(3),
                self.q * get(6),
                [v[9], v[10]],
            )?;
        }
        if idx.iter().any(|&x| x as usize >= mesh.pos.len()) {
            return Err("GPU index out of bounds".into());
        }
        mesh.index.extend_from_slice(idx);
        if let Some(pad) = &self.pad {
            pad.cap(&mut mesh, self.n)?;
        }
        Ok(mesh)
    }
}
pub(crate) fn sample(s: &Value) -> Result<Surface> {
    use rayon::prelude::*;
    let n = dimensions(s)?[0] as usize;
    let mut r = Surface {
        groups: 1,
        ..Default::default()
    };
    if s["type"] == "turned" {
        lathe(s, n, Some(&mut r))?;
    } else {
        let pad = Pad::read(s)?;
        if s["type"] == "upholstery" {
            r.kind = 1;
            r.n = n;
            r.rows = 67;
            r.q = pad.q;
            r.center = pad.c;
            r.data.extend([pad.tile, pad.perimeter(pad.corner)]);
            r.data.resize(2 + n * 65 * 6, 0.);
            let du = 0.92 / n as f32;
            r.data[2..]
                .par_chunks_exact_mut(6 * n)
                .enumerate()
                .for_each(|(j, row)| {
                    for (i, item) in row.chunks_exact_mut(6).enumerate() {
                        let u = i as f32 / n as f32;
                        let p = pad.point(u, j);
                        let tangent = pad.point(u + du, j) - pad.point(u - du, j);
                        item[..3].copy_from_slice(&p.to_array());
                        item[3..].copy_from_slice(&tangent.to_array());
                    }
                });
            r.pad = Some(pad);
        } else {
            pad.sweep(s, n, s["type"] == "stitch", Some(&mut r))?;
        }
    }
    Ok(r)
}

pub fn build(s: &Value, n: usize) -> Result<Mesh> {
    if s["type"] == "turned" {
        return turned(s, n);
    }
    let pad = Pad::read(s)?;
    match s["type"].as_str() {
        Some("upholstery") => pad.body(n),
        Some("welt") => pad.thread(s, n, false),
        Some("stitch") => pad.thread(s, n, true),
        _ => Err("Invalid craft geometry".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn sloping_axis_retains_flat_end_cuts() {
        let s = json!({"type":"turned","center_m":[0,0,0],"lean_m":[0.025,-0.025,0.],
            "profile_m":[[0.02,0,0],[0.03,0.15,0],[0.005,0.15,0],[0.005,0,0]]});
        let m = turned(&s, 48).unwrap();
        // Mesh::vertex has already mapped engineering Z to glTF Y.
        assert!(m.pos[..49].iter().all(|p| p[1] == 0.));
        assert!(m.pos[49..98].iter().all(|p| p[1] == 0.15));
        assert!((m.pos[49][0] - 0.055).abs() < 1e-6);
    }
    #[test]
    fn load_depresses_only_the_seat_face() {
        let mut spec = json!({"type":"upholstery","center_m":[0,0,0],"size_m":[0.74,0.68,0.19],
            "corner_m":0.09,"roll_m":0.05,"crown_m":0.02,"press_m":[0,0,0.012]});
        let p = Pad::read(&spec).unwrap();
        assert_eq!(p.indentation(Vec3::ZERO, 1., 1.), 0.012);
        assert_eq!(p.indentation(Vec3::ZERO, -1., 1.), 0.);
        assert_eq!(p.indentation(Vec3::ZERO, 1., 0.), 0.);
        spec["press_m"] = json!([0, 0, 0.1]);
        assert!(Pad::read(&spec).is_err());
    }
    #[test]
    fn closed_patches_and_trim() {
        for kind in ["upholstery", "stitch", "welt", "turned"] {
            let s = if kind == "turned" {
                json!({"type":kind,"center_m":[0,0,0],"profile_m":[[0.07,0,0],[0.11,0.1,0.002],[0.10,0.1,0],[0.06,0,0]],"flutes":20})
            } else {
                json!({"type":kind,"center_m":[0,0,0],"size_m":[0.74,0.68,0.19],"corner_m":0.09,"roll_m":0.05,"crown_m":0.02,"fold_m":0.002,"phase":2})
            };
            let m = build(&s, dimensions(&s).unwrap()[0] as usize).unwrap();
            for ix in m.index.chunks_exact(3) {
                let p = |j: usize| Vec3::from(m.pos[ix[j] as usize]);
                let face = (p(1) - p(0)).cross(p(2) - p(0));
                assert!(face.length_squared() > 0., "{kind} degenerate face");
                if kind != "stitch" && kind != "turned" {
                    let normal: Vec3 = ix.iter().map(|&k| Vec3::from(m.norm[k as usize])).sum();
                    assert!(normal.dot(face) > 0., "{kind} flipped normals");
                }
            }
        }
    }
}
