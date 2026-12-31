//! Exact triangle planes for unblended shapes, trilinear field gradients
//! for smooth unions and ambiguous cuts. Regularize toward
//! the mean crossing on flat or underspecified cells and bound the update
//! to its owning cell to keep one dual vertex per sign-changing cube.
use super::*;
use glam::Mat3;
use std::collections::HashMap;
// Associate each grid edge with its source plane. Multiple intersections
// may include buried surfaces. In that case use the final union field.
#[derive(Default)]
pub(super) struct Constraints(HashMap<usize, (f32, Vec3)>);
impl Constraints {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
    pub(super) fn build(g: Grid, mode: Mode, parts: &[Part]) -> Result<Self, String> {
        let mut table = Self::default();
        if mode == Mode::Smooth || parts.iter().any(|p| p.radius > 0.) {
            return Ok(table);
        }
        for tri in parts.iter().flat_map(|p| &p.tris) {
            let [a, b, c] = *tri;
            let n = (b - a).cross(c - a).normalize_or_zero();
            for axis in 0..3 {
                let turn = |p: Vec3| Vec3::new(p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3]);
                hits(tri.map(turn), None, |x, y, z| {
                    let mut q = IVec3::ZERO;
                    q[axis] = x.floor() as i32;
                    q[(axis + 1) % 3] = y;
                    q[(axis + 2) % 3] = z;
                    table
                        .0
                        .entry(3 * g.id(q) + axis)
                        .and_modify(|e| e.1 = Vec3::ZERO)
                        .or_insert((x.fract() as f32, n));
                });
                if table.len() > 3_000_000 {
                    return Err("Too many Hermite constraints. Increase cell_m.".into());
                }
            }
        }
        Ok(table)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Smooth,
    Feature,
    Adaptive,
}
impl Mode {
    pub(super) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "smooth" => Ok(Self::Smooth),
            "feature" => Ok(Self::Feature),
            "adaptive" => Ok(Self::Adaptive),
            _ => Err("surface must be smooth, feature or adaptive".into()),
        }
    }
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Feature => "feature",
            Self::Adaptive => "adaptive",
        }
    }
    pub(super) fn vertex(
        self,
        v: [f32; 8],
        corners: [Vec3; 8],
        centre: Vec3,
        planes: &Constraints,
        base: usize,
        offset: [usize; 8],
    ) -> (Vec3, f32) {
        if self == Self::Smooth {
            return (centre, 0.);
        }
        let grad = |i: usize| {
            Vec3::new(
                v[i | 1] - v[i & !1],
                v[i | 2] - v[i & !2],
                v[i | 4] - v[i & !4],
            )
        };
        let mut normal = Vec3::ZERO;
        let lambda = if planes.len() > 0 { 0.008 } else { 0.035 };
        let mut a = Mat3::IDENTITY * lambda;
        let mut b = centre * lambda;
        let mut count = 0.;
        for i in 0..8 {
            for bit in [1, 2, 4] {
                let j = i | bit;
                if (v[i] < 0.) == (v[j] < 0.) {
                    continue;
                }
                let key = 3 * (base + offset[i]) + bit.trailing_zeros() as usize;
                let (t, n) = planes
                    .0
                    .get(&key)
                    .copied()
                    .filter(|(_, n)| *n != Vec3::ZERO)
                    .unwrap_or_else(|| {
                        let t = v[i] / (v[i] - v[j]);
                        (t, grad(i).lerp(grad(j), t).normalize_or_zero())
                    });
                let p = corners[i].lerp(corners[j], t);
                normal += n;
                count += 1.;
                a += Mat3::from_cols(n * n.x, n * n.y, n * n.z);
                b += n * n.dot(p);
            }
        }
        let q = (a.inverse() * b).clamp(Vec3::splat(0.025), Vec3::splat(0.975));
        let sharp = ((1. - normal.length() / count) * 18.).clamp(0., 1.);
        let weight = if planes.len() > 0 {
            1.
        } else if self == Self::Feature {
            0.9 + 0.1 * sharp
        } else {
            0.82 + 0.18 * sharp
        };
        (centre.lerp(q, weight), weight)
    }
}

// Split shared edges once. Normal deviation identifies high curvature;
// the endpoint tangent planes predict a curved midpoint. Do not move
// midpoints at a region boundary. Splitting both incident faces with the
// same index also handles all transition patterns without T-junctions.
pub(super) fn refine(net: &mut Net) -> Result<(), String> {
    let mut normals = vec![Vec3::ZERO; net.xyz.len()];
    for &[a, b, c] in &net.faces {
        let [p, q, r] = [a, b, c].map(|i| net.xyz[i as usize]);
        let n = (q - p).cross(r - p);
        for i in [a, b, c] {
            normals[i as usize] += n;
        }
    }
    for n in &mut normals {
        *n = n.normalize_or_zero();
    }
    let mut cut = HashMap::new();
    let old = std::mem::take(&mut net.faces);
    net.faces.reserve(old.len());
    for tri in old {
        let mut mid = [None; 3];
        for i in 0..3 {
            let (u, v) = (tri[i] as usize, tri[(i + 1) % 3] as usize);
            let (a, b) = (normals[u], normals[v]);
            let alignment = a.dot(b);
            if alignment > 0.92 {
                continue;
            }
            if net.xyz.len() >= 2_000_000 && !cut.contains_key(&(u.min(v), u.max(v))) {
                return Err("Too many adaptive vertices. Increase cell_m.".into());
            }
            let key = (u.min(v), u.max(v));
            mid[i] = Some(*cut.entry(key).or_insert_with(|| {
                let (p, q) = (net.xyz[u], net.xyz[v]);
                let e = q - p;
                let mut m = (p + q) * 0.5;
                if net.labels[u] == net.labels[v] && alignment > 0. {
                    m +=
                        ((b * b.dot(e) - a * a.dot(e)) * 0.125).clamp_length_max(e.length() * 0.08);
                }
                let id = net.xyz.len() as u32;
                net.xyz.push(m);
                net.labels.push(net.labels[key.0]);
                id
            }));
        }
        let Some(i) = mid.iter().position(Option::is_some) else {
            net.faces.push(tri);
            continue;
        };
        let [a, b, c] = [0, 1, 2].map(|j| tri[(j + i) % 3]);
        let m = mid[i].unwrap();
        match (mid[(i + 1) % 3], mid[(i + 2) % 3]) {
            (None, None) => net.faces.extend([[a, m, c], [m, b, c]]),
            (Some(n), None) => net.faces.extend([[a, m, c], [m, b, n], [m, n, c]]),
            (None, Some(k)) => net.faces.extend([[a, m, k], [k, m, c], [m, b, c]]),
            (Some(n), Some(k)) => net
                .faces
                .extend([[a, m, k], [m, b, n], [k, n, c], [m, n, k]]),
        }
    }
    net.stats["refined_edges"] = Value::from(cut.len());
    Ok(())
}
