//! Signed distances from closed triangle shells and a shared, indexed surface net.
//! Work in voxel units to keep the numerical tolerances independent of scene scale.
use glam::{IVec3, Vec3};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

mod feature;
mod sparse;
const FAR: f32 = 1.0e6;
const LIMIT: usize = 32_000_000;

#[derive(Clone, Copy)]
struct Grid {
    size: IVec3,
    step: [usize; 3],
    n: usize,
}
impl Grid {
    fn new(size: IVec3) -> Result<Self, String> {
        let [x, y, z] = size.to_array().map(|v| v as usize);
        let n = x.saturating_mul(y).saturating_mul(z);
        if n > LIMIT || size.min_element() < 3 {
            return Err("Fusion grid out of range. Increase cell_m.".into());
        }
        Ok(Self {
            size,
            step: [1, x, x * y],
            n,
        })
    }
    fn id(self, p: IVec3) -> usize {
        p.x as usize + self.step[1] * p.y as usize + self.step[2] * p.z as usize
    }
}

// Squared point-triangle distance including the edge and vertex regions.
fn closest(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0. && d2 <= 0. {
        return ap.length_squared();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0. && d4 <= d3 {
        return bp.length_squared();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return (ap - ab * (d1 / (d1 - d3))).length_squared();
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0. && d5 <= d6 {
        return cp.length_squared();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return (ap - ac * (d2 / (d2 - d6))).length_squared();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 >= d3 && d5 >= d6 {
        return (bp - (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)))).length_squared();
    }
    let n = ab.cross(ac);
    ap.dot(n).powi(2) / n.length_squared()
}

type Tri = [Vec3; 3];
fn bounds(tris: &[Tri]) -> (Vec3, Vec3) {
    tris.iter()
        .flatten()
        .fold((Vec3::splat(FAR), Vec3::splat(-FAR)), |(l, h), &p| {
            (l.min(p), h.max(p))
        })
}

// Count crossings along X. Half-open ownership gives a shared edge one hit.
fn crossings(a: Vec3, b: Vec3, c: Vec3, g: Grid, sign: &mut [bool], slice: Option<i32>) {
    hits([a, b, c], slice, |x, y, z| {
        sign[g.id(IVec3::new(
            x.ceil() as i32,
            y,
            if slice.is_some() { 0 } else { z },
        ))] ^= true;
    });
}
fn hits(tri: Tri, slice: Option<i32>, mut emit: impl FnMut(f64, i32, i32)) {
    let [a, mut b, mut c] = tri.map(|p| p.as_dvec3());
    let edge = |p: glam::DVec3, q: glam::DVec3, y: f64, z: f64| {
        (q.y - p.y) * (z - p.z) - (q.z - p.z) * (y - p.y)
    };
    let det = edge(a, b, c.y, c.z);
    if det == 0. {
        return;
    }
    if det < 0. {
        std::mem::swap(&mut b, &mut c);
    }
    let inside = |v: f64, p: glam::DVec3, q: glam::DVec3| {
        v > 0. || (v == 0. && (p.z < q.z || (p.z == q.z && p.y < q.y)))
    };
    let lo = a.min(b).min(c).ceil().as_ivec3();
    let hi = a.max(b).max(c).floor().as_ivec3();
    for z in slice.map_or(lo.z, |z| lo.z.max(z))..=slice.map_or(hi.z, |z| hi.z.min(z)) {
        for y in lo.y..=hi.y {
            let u = edge(b, c, y as f64, z as f64);
            let v = edge(c, a, y as f64, z as f64);
            let w = edge(a, b, y as f64, z as f64);
            if inside(u, b, c) && inside(v, c, a) && inside(w, a, b) {
                emit((a.x * u + b.x * v + c.x * w) / det.abs(), y, z);
            }
        }
    }
}

// Exact near the boundary. Extend the unsigned distance in the blend band
// by solving |grad d|=1 from all eight sweep directions.
fn distances(tris: &[Tri], g: Grid) -> Result<Vec<f32>, String> {
    let mut d = vec![FAR; g.n];
    let mut sign = vec![false; g.n];
    for &[a, b, c] in tris {
        if (b - a).cross(c - a).length_squared() <= 1e-23 {
            return Err("Degenerate fusion input face".into());
        }
        crossings(a, b, c, g, &mut sign, None);
        let lo = (a.min(b).min(c) - 2.).ceil().as_ivec3();
        let hi = (a.max(b).max(c) + 2.).floor().as_ivec3();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let p = IVec3::new(x, y, z);
                    let slot = &mut d[g.id(p)];
                    *slot = slot.min(closest(p.as_vec3(), a, b, c));
                }
            }
        }
    }
    for v in &mut d {
        *v = if *v <= 4. { v.sqrt() } else { FAR };
    }
    let [_, sy, sz] = g.step;
    let [nx, ny, nz] = g.size.to_array();
    for sweep in 0..8 {
        let flip = |i, n, bit| if sweep & bit == 0 { i } else { n - 1 - i };
        for z in 1..nz - 1 {
            for y in 1..ny - 1 {
                let row = g.id(IVec3::new(0, flip(y, ny, 2), flip(z, nz, 4)));
                for x in 1..nx - 1 {
                    let i = row + flip(x, nx, 1) as usize;
                    if d[i] <= 2. {
                        continue;
                    }
                    let u = d[i - 1].min(d[i + 1]);
                    let v = d[i - sy].min(d[i + sy]);
                    let w = d[i - sz].min(d[i + sz]);
                    let a = u.min(v).min(w);
                    if a >= d[i] {
                        continue;
                    }
                    let c = u.max(v).max(w);
                    let b = u.max(v).min(u.min(v).max(w));
                    let mut t = a + 1.;
                    if t > b {
                        t = (a + b + (2. - (a - b).powi(2)).max(0.).sqrt()) * 0.5;
                        if t > c {
                            let h = 3. - (a - b).powi(2) - (a - c).powi(2) - (b - c).powi(2);
                            t = (a + b + c + h.max(0.).sqrt()) / 3.;
                        }
                    }
                    d[i] = d[i].min(t);
                }
            }
        }
    }
    for (row, hits) in d.chunks_mut(sy).zip(sign.chunks(sy)) {
        let mut inside = false;
        for (v, &toggle) in row.iter_mut().zip(hits) {
            inside ^= toggle;
            if inside {
                *v = -*v;
            }
        }
        if inside {
            return Err("Unpaired crossings. Check for open skins.".into());
        }
    }
    Ok(d)
}

struct Part {
    tris: Vec<Tri>,
    radius: f32,
    base: f32,
    // Optional spatial falloff for wide fillets, e.g. a shoulder next to a bent arm.
    joint: Option<(Vec3, f32)>,
}

fn field(parts: &[Part], g: Grid) -> Result<(Vec<f32>, Vec<u32>), String> {
    let mut sdf = vec![FAR; g.n];
    let mut owners = vec![0; g.n];
    for (index, part) in parts.iter().enumerate() {
        let margin = parts[index..].iter().map(|p| p.radius).fold(0., f32::max);
        let (l, h) = bounds(&part.tris);
        let lo = (l - margin - 4.).floor().as_ivec3().max(IVec3::ZERO);
        let hi = (h + margin + 4.).ceil().as_ivec3().min(g.size - IVec3::ONE);
        let local = Grid::new(hi - lo + IVec3::ONE)?;
        let tris: Vec<_> = part
            .tris
            .iter()
            .map(|t| t.map(|v| v - lo.as_vec3()))
            .collect();
        let d = distances(&tris, local)?;
        for z in 1..local.size.z - 1 {
            for y in 1..local.size.y - 1 {
                let q = IVec3::new(0, y, z);
                let start = g.id(q + lo);
                let row = local.id(q);
                for x in 1..local.step[1] - 1 {
                    let i = start + x;
                    let (a, b) = (sdf[i], d[row + x]);
                    if b < a {
                        owners[i] = index as u32;
                    }
                    let mut k = part.radius;
                    if let Some((center, r)) = part.joint {
                        let p = (q + lo).as_vec3() + Vec3::X * x as f32;
                        let t = (2. - 2. * p.distance(center) / r).clamp(0., 1.);
                        k = part.base + (k - part.base) * t * t * (3. - 2. * t);
                    }
                    let overlap = (k - (a - b).abs()).max(0.);
                    sdf[i] = a.min(b) - 0.25 * overlap * overlap / k.max(1e-8);
                }
            }
        }
    }
    Ok((sdf, owners))
}

// Sample a shared vertex in each sign-changing cube, then join the four
// incident cells around each crossing edge. One ring per edge, no seams.
pub(crate) struct Net {
    pub(crate) xyz: Vec<Vec3>,
    pub(crate) labels: Vec<u32>,
    pub(crate) faces: Vec<[u32; 3]>,
    pub(crate) stats: Value,
}
pub fn run() -> Result<(), String> {
    let mut input = io::stdin().lock();
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| e.to_string())?;
    let header: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    let net = fuse(&header, input)?;
    let xyz: Vec<_> = net.xyz.iter().map(Vec3::to_array).collect();
    let mut out = io::stdout().lock();
    for bytes in [
        bytemuck::cast_slice(&[xyz.len() as u32, net.faces.len() as u32]),
        bytemuck::cast_slice(&xyz),
        bytemuck::cast_slice(&net.labels),
        bytemuck::cast_slice(&net.faces),
    ] {
        out.write_all(bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Accept the same triangle stream from either the legacy worker or the in-process modeller.
pub(crate) fn fuse(header: &Value, mut input: impl Read) -> Result<Net, String> {
    let number = |v: &Value| {
        v.as_f64()
            .map(|x| x as f32)
            .filter(|x| x.is_finite())
            .ok_or("Invalid fusion number")
    };
    let cell = number(&header["cell_m"])?;
    if cell <= 0. {
        return Err("Expected positive cell_m".into());
    }
    let mut parts = Vec::new();
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(-f32::MAX));
    let mut longest = 0.0f32;
    let mut budget = 2_000_000;
    for item in header["parts"].as_array().ok_or("No fusion inputs")? {
        let n = item["faces"].as_u64().ok_or("Missing face count")?;
        if n < 4 || n > budget {
            return Err("Fusion requires 4..2000000 faces in total".into());
        }
        budget -= n;
        let mut raw = vec![[[0.0f32; 3]; 3]; n as usize];
        input
            .read_exact(bytemuck::cast_slice_mut(&mut raw))
            .map_err(|e| e.to_string())?;
        let mut tris = Vec::with_capacity(n as usize);
        for t in raw {
            let tri = t.map(Vec3::from_array);
            for p in tri {
                if !p.is_finite() {
                    return Err("Invalid fusion position".into());
                }
                low = low.min(p);
                high = high.max(p);
            }
            tris.push(tri);
        }
        let radius = number(&item["radius_m"])? / cell;
        if radius < 0. || radius > 512. {
            return Err("Invalid blend radius".into());
        }
        longest = longest.max(radius);
        let joint = if let Some(c) = item["center_m"].as_array() {
            if c.len() != 3 {
                return Err("Invalid joint location".into());
            }
            let r = number(&item["reach_m"])? / cell;
            if r <= 0. {
                return Err("Invalid joint reach".into());
            }
            Some((Vec3::new(number(&c[0])?, number(&c[1])?, number(&c[2])?), r))
        } else {
            None
        };
        let base = if joint.is_some() {
            number(&item["base_m"])? / cell
        } else {
            0.
        };
        if !(0.0..=radius).contains(&base) {
            return Err("Invalid minimum radius".into());
        }
        parts.push(Part {
            tris,
            radius,
            base,
            joint,
        });
    }
    if !(2..=128).contains(&parts.len()) {
        return Err("Select 2..128 skins".into());
    }
    let origin = low - (Vec3::new(5.31, 5.47, 5.63) + longest) * cell;
    let extent = ((high - origin) / cell + longest + 6.).ceil();
    if !extent.is_finite() || !origin.is_finite() {
        return Err("Non-finite fusion bounds".into());
    }
    let size = extent.as_ivec3();
    let [x, y, z] = size.to_array().map(|x| x as usize);
    let n = x.saturating_mul(y).saturating_mul(z);
    if size.min_element() < 3
        || size.max_element() > 16384
        || n > 512_000_000
        || x * y > 2_000_000
        || y * z > 8_000_000
    {
        return Err("Fusion grid out of range. Increase cell_m.".into());
    }
    let mode = match header.get("surface") {
        None => feature::Mode::Smooth,
        Some(v) => feature::Mode::parse(v.as_str().ok_or("expected surface mode")?)?,
    };
    // A large support radius on finely tessellated inputs can make
    // direct point/triangle tests more expensive than fast sweeping.
    let support = longest + parts.iter().map(|p| p.radius * 0.25).sum::<f32>();
    let sparse = match header.get("backend").map(Value::as_str) {
        None | Some(Some("auto")) => n > LIMIT || (n >= 250_000 && support <= 9.),
        Some(Some("sparse")) => true,
        Some(Some("dense")) => false,
        _ => return Err("fusion backend must be auto, dense or sparse".into()),
    };
    let g = if sparse {
        Grid {
            size,
            step: [1, x, x * y],
            n,
        }
    } else {
        Grid::new(size)?
    };
    for p in &mut parts {
        for v in p.tris.iter_mut().flatten() {
            *v = (*v - origin) / cell;
        }
        if let Some((c, _)) = &mut p.joint {
            *c = (*c - origin) / cell;
        }
    }
    let layers = if sparse {
        sparse::field(&parts, g)?
    } else {
        let (d, owners) = field(&parts, g)?;
        d.chunks(g.step[2])
            .zip(owners.chunks(g.step[2]))
            .map(|(d, o)| sparse::Layer::pack(g, d, o))
            .collect()
    };
    let planes = feature::Constraints::build(g, mode, &parts)?;
    drop(parts);
    let mut net = sparse::extract(g, layers, mode, planes)?;
    net.stats["backend"] = Value::from(if sparse { "sparse" } else { "dense" });
    for v in &mut net.xyz {
        *v = *v * cell + origin;
    }
    Ok(net)
}
