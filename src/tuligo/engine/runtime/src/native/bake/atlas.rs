//! Orthographic UV charts for static triangle meshes. Adjacent triangles share
//! a chart only when they have a common oriented projection. A second pass
//! cuts folded sheets that also intersect farther away in that projection.
//! The original vertex/face order is unchanged; callers split UV seams on write.
use super::*;
use glam::DVec2;
use std::collections::{BTreeSet, HashMap};

const NONE: u32 = u32::MAX;
type Corners = [Vec2; 3];

fn orient([a, b, c]: Corners) -> f64 {
    (b.as_dvec2() - a.as_dvec2()).perp_dot(c.as_dvec2() - a.as_dvec2())
}

// Project onto the plane with greatest projected area. The winding is
// positive for all six choices, even on the back of a thin sheet.
fn project(tri: &Tri) -> Result<(usize, Corners, Vec3, f64)> {
    let [a, b, c] = tri.p.map(|v| v.as_dvec3());
    let n = (b - a).cross(c - a);
    let area = n.length();
    if !area.is_finite() {
        return Err("UV atlas needs finite triangles".into());
    }
    if area == 0. {
        return Ok((0, [Vec2::ZERO; 3], Vec3::ZERO, 0.));
    }
    let axis = (0..3)
        .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
        .unwrap();
    let back = n[axis] < 0.;
    let u = (axis + 1 + back as usize) % 3;
    let v = (axis + 2 - back as usize) % 3;
    let uv = tri.p.map(|p| Vec2::new(p[u], p[v]));
    Ok((
        axis * 2 + back as usize,
        uv,
        (n / area).as_vec3(),
        area * 0.5,
    ))
}

// Exact coordinates identify coincident corners even in deindexed input.
// No epsilon welding: a very small real gap must remain a UV seam.
fn adjacency(tris: &[Tri], uv: &mut Vec<Corners>, areas: &mut Vec<f64>) -> Result<Vec<[u32; 3]>> {
    let mut vertices = HashMap::new();
    let mut edges = Vec::with_capacity(tris.len() * 3);
    let mut frames = Vec::with_capacity(tris.len());
    for (i, t) in tris.iter().enumerate() {
        let (dir, corners, normal, area) = project(t)?;
        uv.push(corners);
        areas.push(area);
        frames.push((dir, normal));
        if area == 0. {
            continue;
        }
        let ids = t.p.map(|p| {
            let key = p.to_array().map(|x| if x == 0. { 0 } else { x.to_bits() });
            let next = vertices.len() as u32;
            *vertices.entry((t.group, key)).or_insert(next)
        });
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            edges.push((a.min(b), a.max(b), (i * 3 + k) as u32, a < b));
        }
    }
    drop(vertices);
    edges.sort_unstable();
    let mut links = vec![[NONE; 3]; tris.len()];
    for e in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
        // Nonmanifold edges and orientation changes are always seams.
        let [a, b] = e else {
            continue;
        };
        let (i, j) = ((a.2 / 3) as usize, (b.2 / 3) as usize);
        if a.3 != b.3
            && tris[i].mat == tris[j].mat
            && frames[i].0 == frames[j].0
            && frames[i].1.dot(frames[j].1) >= 0.5
        {
            links[i][(a.2 % 3) as usize] = j as u32;
            links[j][(b.2 % 3) as usize] = i as u32;
        }
    }
    Ok(links)
}

fn connected(links: &[[u32; 3]], colors: &[usize], areas: &[f64]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; links.len()];
    let mut parts = Vec::new();
    for start in 0..links.len() {
        if seen[start] || areas[start] == 0. {
            continue;
        }
        seen[start] = true;
        let mut ids = vec![start];
        let mut cursor = 0;
        while cursor < ids.len() {
            let i = ids[cursor];
            cursor += 1;
            for &j in &links[i] {
                if j != NONE {
                    let j = j as usize;
                    if !seen[j] && colors[j] == colors[i] {
                        ids.push(j);
                        seen[j] = true;
                    }
                }
            }
        }
        parts.push(ids);
    }
    parts
}

// Separating axes of two positively wound projected triangles. Test open
// interiors so adjacent charts may share an edge without a false conflict.
fn overlap(a: Corners, b: Corners) -> bool {
    fn separated(a: Corners, b: Corners) -> bool {
        (0..3).any(|i| b.iter().all(|&v| orient([a[i], a[(i + 1) % 3], v]) <= 0.))
    }
    !separated(a, b) && !separated(b, a)
}

fn bounds([a, b, c]: Corners) -> (Vec2, Vec2) {
    (a.min(b).min(c), a.max(b).max(c))
}

// Sweep the dimension with the shortest average normalized extent.
// Each triangle gets the lowest color not used by any intersecting face.
// Rechecking connectivity after the split prevents very sparse islands.
fn split(ids: &[usize], uv: &[Corners], colors: &mut [usize]) -> Result<usize> {
    if ids.len() <= 2 {
        return Ok(0);
    }
    let mut rows = Vec::with_capacity(ids.len());
    let mut lo = Vec2::splat(f32::INFINITY);
    let mut hi = Vec2::splat(f32::NEG_INFINITY);
    let mut sum = DVec2::ZERO;
    for &id in ids {
        let (a, b) = bounds(uv[id]);
        lo = lo.min(a);
        hi = hi.max(b);
        sum += b.as_dvec2() - a.as_dvec2();
        rows.push((id, a, b));
    }
    let width = sum / (hi.as_dvec2() - lo.as_dvec2());
    let x = usize::from(width.x > width.y);
    let y = 1 - x;
    rows.sort_unstable_by(|a, b| a.1[x].total_cmp(&b.1[x]).then(a.0.cmp(&b.0)));
    // Subdivide the transverse axis for broad charts. Bounding the
    // number of bins by inverse average extent caps total references.
    let count = if ids.len() < 256 {
        1
    } else {
        ((ids.len() as f64).sqrt().min(ids.len() as f64 / width[y])).clamp(1., 512.) as usize
    };
    let step = count as f64 / (hi[y] as f64 - lo[y] as f64);
    let bin = |q: f32| (((q as f64 - lo[y] as f64) * step) as usize).min(count - 1);
    let mut active = vec![Vec::<(usize, Vec2, Vec2, usize)>::new(); count];
    let mut blocked = Vec::new();
    let mut cuts = 0;
    let mut work = 0usize;
    for (i, a, b) in rows {
        blocked.clear();
        let first = bin(a[y]);
        let last = bin(b[y]);
        for (offset, bucket) in active[first..=last].iter_mut().enumerate() {
            work += bucket.len();
            if work > 500_000_000 {
                return Err(
                    "UV projection too complex; split the mesh into smaller primitives".into(),
                );
            }
            bucket.retain(|&(j, c, d, other)| {
                if d[x] <= a[x] {
                    return false;
                }
                if first + offset == first.max(other)
                    && c[y] < b[y]
                    && d[y] > a[y]
                    && overlap(uv[i], uv[j])
                {
                    let k = colors[j];
                    if k >= blocked.len() {
                        blocked.resize(k + 1, false);
                    }
                    blocked[k] = true;
                }
                true
            });
            bucket.push((i, a, b, first));
        }
        let color = blocked.iter().position(|x| !x).unwrap_or(blocked.len());
        colors[i] = color;
        cuts += usize::from(color > 0);
    }
    Ok(cuts)
}

struct Chart {
    ids: Vec<usize>,
    origin: DVec2,
    right: DVec2,
    lo: DVec2,
    extent: DVec2,
    // Physical dimensions adjusted for projection area loss, in metres.
    size: DVec2,
    anchor: DVec2,
}

fn rotate(v: DVec2, right: DVec2) -> DVec2 {
    DVec2::new(v.dot(right), right.perp_dot(v))
}
fn perp(a: DVec2) -> DVec2 {
    DVec2::new(-a.y, a.x)
}

impl Chart {
    fn new(ids: Vec<usize>, uv: &[Corners], areas: &[f64]) -> Self {
        let origin = uv[ids[0]][0].as_dvec2();
        let mut area = 0.;
        let mut planar = 0.;
        let mut large = ids[0];
        let mut max = 0.;
        let mut sum = DVec2::ZERO;
        let mut square = DVec2::ZERO;
        let mut product = 0.;
        for &id in &ids {
            let a = orient(uv[id]) * 0.5;
            if a > max {
                max = a;
                large = id;
            }
            planar += a;
            area += areas[id];
            for p in uv[id] {
                let v = p.as_dvec2() - origin;
                sum += v;
                square += v * v;
                product += v.x * v.y;
            }
        }
        // A diagonal long beam can otherwise waste most of the atlas. Try
        // the principal axis and the edges of the largest face as well as XY.
        let count = (ids.len() * 3) as f64;
        let cov = square - sum * sum / count;
        let xy = product - sum.x * sum.y / count;
        let angle = (2. * xy).atan2(cov.x - cov.y) * 0.5;
        let [a, b, c] = uv[large].map(|p| p.as_dvec2() - origin);
        let candidates = [
            DVec2::X,
            DVec2::from_angle(angle),
            (b - a).normalize(),
            (c - b).normalize(),
            (a - c).normalize(),
        ];
        let mut best = f64::INFINITY;
        let mut right = DVec2::X;
        let mut lo = DVec2::ZERO;
        let mut extent = DVec2::ZERO;
        for axis in candidates {
            let mut min = DVec2::splat(f64::INFINITY);
            let mut max = DVec2::splat(f64::NEG_INFINITY);
            for &id in &ids {
                for p in uv[id] {
                    let q = rotate(p.as_dvec2() - origin, axis);
                    min = min.min(q);
                    max = max.max(q);
                }
            }
            let delta = max - min;
            let cost = delta.x * delta.y;
            if cost < best * 0.999999 {
                best = cost;
                if delta.x > delta.y {
                    right = perp(axis);
                    lo = DVec2::new(min.y, -max.x);
                    extent = DVec2::new(delta.y, delta.x);
                } else {
                    right = axis;
                    lo = min;
                    extent = delta;
                }
            }
        }
        let size = extent * (area / planar).sqrt();
        let anchor = (rotate((a + b + c) / 3., right) - lo) / extent;
        Self {
            ids,
            origin,
            right,
            lo,
            extent,
            size,
            anchor,
        }
    }
    fn map(&self, p: Vec2) -> DVec2 {
        (rotate(p.as_dvec2() - self.origin, self.right) - self.lo) / self.extent
    }
    fn span(&self, density: f64) -> DVec2 {
        (self.size * density).max(DVec2::ONE)
    }
}

// Tallest first, best-fit shelves. Order is deterministic and independent
// of vertex hashing. A texel centre is always aligned with the barycentre
// of the largest triangle, even on an island smaller than a texel.
fn pack(charts: &[Chart], size: usize, pad: usize, density: f64) -> Option<Vec<DVec2>> {
    let mut shelves = BTreeSet::new();
    let mut used = 0usize;
    let mut origins = Vec::with_capacity(charts.len());
    for chart in charts {
        let span = chart.span(density);
        let w = span.x.ceil() as usize + 2 * pad + 1;
        let h = span.y.ceil() as usize + 2 * pad + 1;
        if w > size || h > size {
            return None;
        }
        let (left, y) = if let Some(pair) = shelves.range((w, 0)..).next().copied() {
            shelves.remove(&pair);
            pair
        } else {
            let y = used;
            used += h;
            if used > size {
                return None;
            }
            (size, y)
        };
        if left - w >= 2 * pad + 2 {
            shelves.insert((left - w, y));
        }
        let corner = DVec2::new((size - left + pad) as f64, (y + pad) as f64);
        let delta = DVec2::splat(0.5) - chart.anchor * span;
        origins.push(corner + (delta - delta.floor()));
    }
    Some(origins)
}

pub(super) fn unwrap(tris: &[Tri], size: usize, pad: usize) -> Result<(Vec<Corners>, Value)> {
    if tris.is_empty()
        || tris.len() > u32::MAX as usize / 3
        || size == 0
        || size > 16384
        || pad > size / 2
    {
        return Err("invalid atlas geometry, size or padding".into());
    }
    let mut uv = Vec::with_capacity(tris.len());
    let mut areas = Vec::with_capacity(tris.len());
    let links = adjacency(tris, &mut uv, &mut areas)?;
    let mut colors = vec![0usize; tris.len()];
    let mut parts = connected(&links, &colors, &areas);
    let mut conflicts = 0;
    for ids in &parts {
        conflicts += split(ids, &uv, &mut colors)?;
    }
    if conflicts > 0 {
        parts = connected(&links, &colors, &areas);
    }
    if parts.is_empty() {
        return Err("UV atlas has no nondegenerate triangles".into());
    }
    let capacity = (size / (2 * pad + 2)).pow(2);
    if parts.len() > capacity {
        return Err(format!("{} UV charts exceed the capacity of {} at {} px with {} px padding; increase size or reduce padding",parts.len(),capacity,size,pad));
    }
    let mut charts: Vec<_> = parts
        .into_iter()
        .map(|ids| Chart::new(ids, &uv, &areas))
        .collect();
    // A long curved rail could force every other island to its low texel
    // density. Cut large narrow strips along their natural long axis.
    let target = areas.iter().sum::<f64>().sqrt() * 0.7;
    let mut sections = 0;
    for (i, c) in charts.iter().enumerate() {
        let slices = if c.ids.len() > 48 && c.size.y > c.size.x * 5. {
            (c.size.y / target).ceil().clamp(1., 8.) as usize
        } else {
            1
        };
        sections += slices - 1;
        for &id in &c.ids {
            let slice = if slices == 1 {
                0
            } else {
                let mean = uv[id].iter().map(|&p| c.map(p).y).sum::<f64>() / 3.;
                ((mean * slices as f64) as usize).min(slices - 1)
            };
            colors[id] = i * 8 + slice;
        }
    }
    if sections > 0 {
        let parts = connected(&links, &colors, &areas);
        if parts.len() <= capacity {
            charts = parts
                .into_iter()
                .map(|ids| Chart::new(ids, &uv, &areas))
                .collect();
        }
    }
    drop(links);
    charts.sort_unstable_by(|a, b| b.size.y.total_cmp(&a.size.y).then(a.ids[0].cmp(&b.ids[0])));
    let mut density = 0.;
    let mut high = size as f64 / charts[0].size.y;
    let mut origins =
        pack(&charts, size, pad, density).ok_or("UV atlas cannot fit at requested size")?;
    for _ in 0..18 {
        let mid = (density + high) * 0.5;
        if let Some(layout) = pack(&charts, size, pad, mid) {
            density = mid;
            origins = layout;
        } else {
            high = mid;
        }
    }
    let mut filled = 0.;
    let mut small = 0;
    for (chart, origin) in charts.iter().zip(origins) {
        let span = chart.span(density);
        if chart.size.x * density < 1. {
            small += 1;
        }
        for &i in &chart.ids {
            uv[i] = uv[i].map(|p| ((origin + chart.map(p) * span) / size as f64).as_vec2());
            let area = orient(uv[i]) * 0.5;
            if !area.is_finite() || area <= 0. {
                return Err(format!(
                    "UV precision loss on triangle {i}; remove sliver faces or split the model"
                ));
            }
            filled += area;
        }
        // Converting to GLB's f32 can round close boundaries onto each other.
        if split(&chart.ids, &uv, &mut colors)? > 0 {
            return Err(
                "UV overlap at GLB precision; split the mesh or remove nearly coincident faces"
                    .into(),
            );
        }
    }
    let degenerate = areas.iter().filter(|&&a| a == 0.).count();
    if degenerate > 0 {
        // Preserve index correspondence without consuming atlas space.
        // A zero-area face only references its own primitive's region.
        let mut representative = HashMap::<(usize, usize), usize>::new();
        for (i, t) in tris.iter().enumerate() {
            if areas[i] == 0. {
                continue;
            }
            let best = representative.entry((t.group, t.mat)).or_insert(i);
            if areas[i] > areas[*best] {
                *best = i;
            }
        }
        for (i, t) in tris.iter().enumerate() {
            if areas[i] == 0. {
                let center =
                    representative
                        .get(&(t.group, t.mat))
                        .map_or(Vec2::splat(0.5), |&id| {
                            let [a, b, c] = uv[id];
                            (a + b + c) / 3.
                        });
                uv[i] = [center; 3];
            }
        }
    }
    Ok((
        uv,
        json!({"degenerate_faces":degenerate,"method":"connected_planar","charts":charts.len(),"padding_px":pad,
        "overlap_faces_split":conflicts,"texels_per_metre":density,"area_fraction":filled,
        "min_width_charts":small,"surface_m2":areas.iter().sum::<f64>()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn face(p: [Vec3; 3]) -> Tri {
        Tri {
            p,
            n: [Vec3::Z; 3],
            uv: None,
            mat: 0,
            group: 0,
        }
    }
    #[test]
    fn quad_shares_uv_and_respects_group_and_material_seams() {
        let mut tris = [
            face([Vec3::ZERO, Vec3::X, Vec3::ONE - Vec3::Z]),
            face([Vec3::new(-0., 0., 0.), Vec3::ONE - Vec3::Z, Vec3::Y]),
        ];
        let (uv, info) = unwrap(&tris, 128, 3).unwrap();
        assert_eq!(info["charts"], 1);
        assert_eq!(uv[0][0], uv[1][0]);
        assert_eq!(uv[0][2], uv[1][1]);
        assert!(info["area_fraction"].as_f64().unwrap() > 0.85);
        tris[1].mat = 1;
        assert_eq!(unwrap(&tris, 128, 3).unwrap().1["charts"], 2);
        tris[1].mat = 0;
        tris[1].group = 1;
        assert_eq!(unwrap(&tris, 128, 3).unwrap().1["charts"], 2);
    }

    #[test]
    fn connected_spiral_has_no_stacked_uv() {
        // A quarter turn repeats in XY at a different elevation.
        let point = |i: usize, r: f32| {
            [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::NEG_Y][i % 4] * r + Vec3::Z * (0.06 * i as f32)
        };
        let mut tris = Vec::new();
        for i in 0..5 {
            let [a, b, c, d] = [
                point(i, 1.),
                point(i, 2.),
                point(i + 1, 2.),
                point(i + 1, 1.),
            ];
            tris.extend([face([a, b, c]), face([a, c, d])]);
        }
        let (uv, info) = unwrap(&tris, 256, 2).unwrap();
        assert!(info["overlap_faces_split"].as_u64().unwrap() > 0);
        assert_eq!(uv, unwrap(&tris, 256, 2).unwrap().0);
        for (i, &a) in uv.iter().enumerate() {
            assert!(orient(a) > 0.);
            for &b in &uv[..i] {
                assert!(!overlap(a, b));
            }
        }
    }

    #[test]
    fn tiny_island_has_a_texel_and_padding() {
        let tris = [
            face([Vec3::ZERO, Vec3::X, Vec3::Y]),
            face([Vec3::Z, Vec3::Z + Vec3::X * 1e-6, Vec3::Z + Vec3::Y * 1e-6]),
        ];
        let (uv, info) = unwrap(&tris, 64, 2).unwrap();
        assert_eq!(info["min_width_charts"], 1);
        for corners in uv {
            let p = (corners[0] + corners[1] + corners[2]) * (64. / 3.);
            assert!((p.fract() - Vec2::splat(0.5)).length() < 1e-4);
            for c in corners {
                assert!(c.min_element() >= 2. / 64. && c.max_element() <= 62. / 64.);
            }
        }
        assert!(unwrap(&tris, 8, 2).is_err());
        assert!(unwrap(&[face([Vec3::ZERO; 3])], 128, 2).is_err());
    }

    #[test]
    fn degenerate_face_reuses_primitive_region_without_an_island() {
        let tris = [face([Vec3::ZERO; 3]), face([Vec3::ZERO, Vec3::X, Vec3::Y])];
        let (uv, info) = unwrap(&tris, 32, 1).unwrap();
        assert_eq!(info["degenerate_faces"], 1);
        assert_eq!(info["charts"], 1);
        let [a, b, c] = uv[1];
        assert_eq!(uv[0], [(a + b + c) / 3.; 3]);
    }
}
