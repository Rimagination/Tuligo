//! Z-up periodic surfaces, analytic layer offsets and rounded rods.
//! Welded samples across the seam have duplicated UVs and identical normals.
use super::{number, require, size, vector, Result};
use glam::{vec3, Vec3};
use rayon::prelude::*;
use serde_json::Value;
use std::f32::consts::{PI, TAU};
#[path = "craft.rs"]
pub(super) mod craft;

pub struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub norm: Vec<[f32; 3]>,
    pub tangent: Vec<[f32; 4]>,
    pub uv: Vec<[f32; 2]>,
    pub index: Vec<u32>,
}
fn gltf(v: Vec3) -> [f32; 3] {
    [v.x, v.z, -v.y]
}
impl Mesh {
    fn new(n: usize) -> Self {
        Self {
            pos: Vec::with_capacity(n),
            norm: Vec::with_capacity(n),
            tangent: Vec::with_capacity(n),
            uv: Vec::with_capacity(n),
            index: Vec::with_capacity(n * 6),
        }
    }
    fn vertex(&mut self, p: Vec3, n: Vec3, t: Vec3, uv: [f32; 2]) -> Result<()> {
        if !p.is_finite() || !n.is_normalized() || !t.is_normalized() {
            return Err("Singular surface or nonfinite tangent".into());
        }
        self.pos.push(gltf(p));
        self.norm.push(gltf(n));
        let [x, y, z] = gltf(t);
        self.tangent.push([x, y, z, 1.]);
        self.uv.push(uv);
        Ok(())
    }
    fn join(&mut self, start: u32, n: u32) {
        for a in start..start + n {
            let b = a + n + 1;
            self.index.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
}
struct Ring {
    c: Vec3,
    major: f32,
    rx: f32,
    rz: f32,
    power: f32,
    wave: f32,
}
impl Ring {
    fn read(s: &Value) -> Result<Self> {
        require(
            s,
            &[
                "type",
                "material",
                "center_m",
                "major_m",
                "radius_m",
                "height_radius_m",
                "power",
                "wave_m",
                "segments",
            ],
        )?;
        let c = vector(s, "center_m")?;
        let major = number(s, "major_m", 0., 1e-5, 1e4)?;
        let rx = number(s, "radius_m", 0., 1e-6, major * 0.98)?;
        let rz = number(s, "height_radius_m", rx, 1e-6, 1e4)?;
        let wave = number(s, "wave_m", 0., 0., (major - rx).min(rx).min(rz) * 0.2)?;
        Ok(Self {
            c,
            major,
            rx,
            rz,
            wave,
            power: number(s, "power", 2., 1.5, 4.)?,
        })
    }
    fn sample(&self, u: f32, t: f32, offset: f32) -> Vec3 {
        let (s, c) = t.sin_cos();
        let (y, x) = u.sin_cos();
        let w = self.wave;
        let a = self.rx + w * (4. * u - 0.4).cos();
        let b = self.rz + w * (3. * u + 0.8).sin();
        let f = (c.abs().powf(self.power) + s.abs().powf(self.power)).powf(-1. / self.power);
        let r = self.major + w * (5. * u).sin() + a * f * c;
        let z = w * (7. * u - 0.2).cos() + b * f * s;
        let normal = vec3(
            c.signum() * c.abs().powf(self.power - 1.) / a,
            s.signum() * s.abs().powf(self.power - 1.) / b,
            0.,
        )
        .normalize();
        let r = r + offset * normal.x;
        self.c + vec3(x * r, y * r, z + offset * normal.y)
    }
}
struct Coat {
    lo: f32,
    hi: f32,
    thickness: f32,
    drops: Vec<Vec3>,
}
impl Coat {
    fn read(s: &Value, b: &Ring) -> Result<Self> {
        require(
            s,
            &[
                "type",
                "material",
                "on",
                "start_deg",
                "end_deg",
                "thickness_m",
                "drops",
                "segments",
            ],
        )?;
        let lo = number(s, "start_deg", 20., -100., 100.)?.to_radians();
        let hi = number(s, "end_deg", 151., 105., 230.)?.to_radians();
        let thickness = number(
            s,
            "thickness_m",
            0.,
            1e-6,
            (b.major - b.rx - 2. * b.wave) * 0.75,
        )?;
        let mut drops = Vec::new();
        if let Some(v) = s.get("drops") {
            let values = v.as_array().ok_or("Expected drops array")?;
            if values.len() > 128 {
                return Err("Too many drops".into());
            }
            for drop in values {
                let d = vector(drop, "")? * (PI / 180.);
                if !(0.001..=PI).contains(&d.y) || !(0.0..=PI).contains(&d.z) {
                    return Err("Use [azimuth, width, extension] in degrees".into());
                }
                drops.push(d);
            }
        }
        Ok(Self {
            lo,
            hi,
            thickness,
            drops,
        })
    }
    fn at(&self, u: f32, v: f32) -> (f32, f32) {
        let mut lo = self.lo;
        for d in &self.drops {
            let x = 2. * ((u - d.x) * 0.5).sin() / d.y;
            lo = lo.min(self.lo - d.z * (-0.5 * x * x).exp());
        }
        let lo = lo.max(self.hi - TAU + 0.15);
        let (s, c) = v.sin_cos();
        // Fold one smooth shell around its lip. The inner face is embedded
        // 10% of the thickness into its parent, avoiding coplanar faces.
        (
            lo + (self.hi - lo) * (0.5 - 0.5 * c),
            self.thickness * (0.4 + 0.5 * s),
        )
    }
}
fn torus(s: &Value, parent: Option<&Value>, n: usize, m: usize) -> Result<Mesh> {
    let base = Ring::read(parent.unwrap_or(s))?;
    let coat = parent.map(|_| Coat::read(s, &base)).transpose()?;
    let mut xyz = vec![Vec3::ZERO; n * m];
    xyz.par_chunks_mut(n).enumerate().for_each(|(j, row)| {
        let v = TAU * j as f32 / m as f32;
        for (i, p) in row.iter_mut().enumerate() {
            let u = TAU * i as f32 / n as f32;
            let (t, d) = coat.as_ref().map_or((v, 0.), |c| c.at(u, v));
            *p = base.sample(u, t, d);
        }
    });
    let mut mesh = Mesh::new((n + 1) * (m + 1));
    let point = |i: usize, j: usize| xyz[(j % m) * n + (i % n)];
    for j in 0..=m {
        for i in 0..=n {
            let du = point(i + 1, j) - point(i + n - 1, j);
            let dv = point(i, j + 1) - point(i, j + m - 1);
            mesh.vertex(
                point(i, j),
                du.cross(dv).normalize(),
                du.normalize(),
                [i as f32 / n as f32, j as f32 / m as f32],
            )?;
        }
        if j > 0 {
            mesh.join(((j - 1) * (n + 1)) as u32, n as u32);
        }
    }
    Ok(mesh)
}
fn capsule(s: &Value, n: usize, m: usize) -> Result<Mesh> {
    require(
        s,
        &["type", "material", "from_m", "to_m", "radius_m", "segments"],
    )?;
    let (a, b) = (vector(s, "from_m")?, vector(s, "to_m")?);
    let r = number(s, "radius_m", 0., 1e-7, 1e4)?;
    let axis = (b - a).try_normalize().ok_or("Capsule ends must differ")?;
    let x = axis.any_orthonormal_vector();
    let y = axis.cross(x);
    let mut mesh = Mesh::new((n + 1) * 2 * m + 2 * n);
    let basis = |u: f32| {
        let (sn, cs) = (TAU * u).sin_cos();
        (x * cs + y * sn, y * cs - x * sn)
    };
    for j in 0..2 * m {
        let t = if j < m {
            (j + 1) as f32 - m as f32
        } else {
            (j - m) as f32
        };
        let (sn, cs) = (t * PI / (2 * m) as f32).sin_cos();
        for i in 0..=n {
            let (rad, tan) = basis((i % n) as f32 / n as f32);
            let normal = axis * sn + rad * cs;
            mesh.vertex(
                if j < m { a } else { b } + normal * r,
                normal,
                tan,
                [i as f32 / n as f32, (j + 1) as f32 / (2 * m + 1) as f32],
            )?;
        }
        if j > 0 {
            mesh.join(((j - 1) * (n + 1)) as u32, n as u32);
        }
    }
    for top in [false, true] {
        for i in 0..n {
            let p = mesh.pos.len() as u32;
            let k = if top {
                ((2 * m - 1) * (n + 1) + i) as u32
            } else {
                i as u32
            };
            let u = (i as f32 + 0.5) / n as f32;
            let sign = if top { 1. } else { -1. };
            mesh.vertex(
                if top { b } else { a } + axis * r * sign,
                axis * sign,
                basis(u).1,
                [u, 0.5 + 0.5 * sign],
            )?;
            mesh.index
                .extend(if top { [k, k + 1, p] } else { [p, k + 1, k] });
        }
    }
    Ok(mesh)
}
// The same six charts give exact flat panels or rounded upholstery. Adjacent
// charts sample identical cube edges, including their duplicated UV seams.
fn block(s: &Value, n: usize, soft: bool) -> Result<Mesh> {
    if soft {
        require(
            s,
            &[
                "type",
                "material",
                "center_m",
                "size_m",
                "power",
                "resolution",
            ],
        )?;
    } else {
        require(s, &["type", "material", "center_m", "size_m"])?;
    }
    let center = vector(s, "center_m")?;
    let half = vector(s, "size_m")? * 0.5;
    if half.min_element() <= 0. {
        return Err("Use positive panel dimensions".into());
    }
    let power = number(s, "power", 4., 2., 12.)?;
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let mut mesh = Mesh::new(6 * (n + 1) * (n + 1));
    for axis in 0..3 {
        for sign in [-1., 1.] {
            let normal = axes[axis] * sign;
            let u = axes[(axis + 1) % 3] * sign;
            let v = axes[(axis + 2) % 3];
            let origin = mesh.pos.len();
            for j in 0..=n {
                for i in 0..=n {
                    let coord = |i: usize| (2. * i as f32 - n as f32) / n as f32;
                    let mut p = normal + u * coord(i) + v * coord(j);
                    let (norm, t) = if soft {
                        let a = p.abs();
                        p /= (a.x.powf(power) + a.y.powf(power) + a.z.powf(power)).powf(1. / power);
                        let d = p.abs();
                        let grad = p.signum()
                            * vec3(
                                d.x.powf(power - 1.),
                                d.y.powf(power - 1.),
                                d.z.powf(power - 1.),
                            )
                            / half;
                        let tangent = u * half - p * half * grad.dot(u * half);
                        (grad.normalize(), tangent.normalize())
                    } else {
                        (normal, u)
                    };
                    mesh.vertex(
                        center + p * half,
                        norm,
                        t,
                        [i as f32 / n as f32, j as f32 / n as f32],
                    )?;
                }
                if j > 0 {
                    mesh.join((origin + (j - 1) * (n + 1)) as u32, n as u32);
                }
            }
        }
    }
    Ok(mesh)
}

// Revolve a closed, counterclockwise radius/height section. Leave the bore
// open through the foot. Per-span normals preserve shoulders and sharp rims.
fn vessel(s: &Value, n: usize) -> Result<Mesh> {
    require(
        s,
        &["type", "material", "center_m", "profile_m", "resolution"],
    )?;
    let center = vector(s, "center_m")?;
    let points = s["profile_m"].as_array().ok_or("Missing profile")?;
    let mut profile = Vec::new();
    for pair in points {
        let row = pair
            .as_array()
            .filter(|x| x.len() == 2)
            .ok_or("Expected [radius_m,height_m]")?;
        let r = row[0].as_f64().ok_or("Missing radius")? as f32;
        let z = row[1].as_f64().ok_or("Missing height")? as f32;
        if !r.is_finite() || !z.is_finite() || r <= 0. {
            return Err("Invalid radial section".into());
        }
        profile.push((r, z));
    }
    profile.push(profile[0]);
    let mut length = 0.;
    let mut area = 0.;
    for w in profile.windows(2) {
        let [(r, z), (a, b)] = [w[0], w[1]];
        length += (a - r).hypot(b - z);
        area += r * b - a * z;
    }
    if area <= 0. {
        return Err("Use counterclockwise radius-height pairs".into());
    }
    let mut mesh = Mesh::new(2 * (n + 1) * points.len());
    let mut offset = 0.;
    for w in profile.windows(2) {
        let start = mesh.pos.len() as u32;
        let dr = w[1].0 - w[0].0;
        let dz = w[1].1 - w[0].1;
        for (k, &(r, z)) in w.iter().enumerate() {
            if k == 1 {
                offset += dr.hypot(dz);
            }
            for i in 0..=n {
                let (y, x) = (TAU * (i % n) as f32 / n as f32).sin_cos();
                mesh.vertex(
                    center + vec3(r * x, r * y, z),
                    vec3(x * dz, y * dz, -dr).normalize(),
                    vec3(-y, x, 0.),
                    [i as f32 / n as f32, offset / length],
                )?;
            }
        }
        mesh.join(start, n as u32);
    }
    Ok(mesh)
}

pub fn dimensions(s: &Value) -> Result<[u32; 2]> {
    if matches!(
        s["type"].as_str(),
        Some("turned" | "upholstery" | "welt" | "stitch")
    ) {
        return craft::dimensions(s);
    }
    if s["type"] == "panel" {
        return Ok([1, 11]);
    }
    if s["type"] == "vessel" || s["type"] == "cushion" {
        let soft = s["type"] == "cushion";
        let r = number(
            s,
            "resolution",
            if soft { 32. } else { 128. },
            4.,
            if soft { 512. } else { 4096. },
        )?;
        if r.fract() != 0. || r as u32 % 4 != 0 {
            return Err("Resolution must be a multiple of four".into());
        }
        let n = r as u32;
        if soft {
            return Ok([n, 6 * (n + 1) - 1]);
        }
        let rows = s["profile_m"]
            .as_array()
            .filter(|v| (3..=4096).contains(&v.len()))
            .ok_or("Expected 3..4096 section points")?;
        return Ok([n, 2 * rows.len() as u32 - 1]);
    }
    let defaults = if s["type"] == "capsule" {
        [32, 8]
    } else {
        [256, 96]
    };
    size(s, "segments", defaults, 4, 4096)
}
pub fn build(s: &Value, parent: Option<&Value>) -> Result<Mesh> {
    let [n, m] = dimensions(s)?.map(|x| x as usize);
    match s["type"].as_str() {
        Some("turned" | "upholstery" | "welt" | "stitch") => craft::build(s, n),
        Some("ring") | Some("coat") => torus(s, parent, n, m),
        Some("capsule") => capsule(s, n, m),
        Some("panel") => block(s, n, false),
        Some("cushion") => block(s, n, true),
        Some("vessel") => vessel(s, n),
        _ => Err("Unknown shape, use ring, coat, capsule, panel, cushion or vessel".into()),
    }
}
