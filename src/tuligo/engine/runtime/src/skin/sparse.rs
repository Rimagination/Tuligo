//! Sparse narrow band, compressed along X. Only two neighbouring slices
//! are expanded during extraction. Air components use six-connected runs,
//! so a sealed void stays sealed even when its centre has no SDF samples.
use super::*;
use feature::Mode;
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy)]
struct Run {
    start: usize,
    end: usize,
    id: usize,
}
#[derive(Default)]
pub(super) struct Layer {
    air: Vec<Run>,
    band: Vec<(u32, f32)>,
    labels: Vec<u8>,
}
impl Layer {
    pub(super) fn pack(g: Grid, d: &[f32], ids: &[u32]) -> Self {
        let mut layer = Self::default();
        for (r, row) in d.chunks_exact(g.step[1]).enumerate() {
            let base = r * g.step[1];
            let mut start = base;
            for (x, &v) in row.iter().enumerate() {
                let i = base + x;
                if v < 0. {
                    if start < i {
                        layer.air.push(Run {
                            start,
                            end: i,
                            id: 0,
                        });
                    }
                    start = i + 1;
                }
                if v.abs() <= 2. {
                    layer.band.push((i as u32, v));
                    layer.labels.push(ids[i] as u8);
                }
            }
            let end = base + row.len();
            if start < end {
                layer.air.push(Run { start, end, id: 0 });
            }
        }
        layer
    }
    fn expand(&self, d: &mut [f32], labels: &mut [u32]) {
        d.fill(-FAR);
        for a in &self.air {
            d[a.start..a.end].fill(FAR);
        }
        for (&(i, v), &label) in self.band.iter().zip(&self.labels) {
            d[i as usize] = v;
            labels[i as usize] = label as u32;
        }
    }
}

// Slice index avoids revisiting every triangle on every plane. The smooth
// minimum lowers the field by at most radius/4 per operation. Any point
// farther than that cumulative displacement plus the largest support radius
// and the output band cannot affect a retained sample.
struct Source<'a> {
    part: &'a Part,
    planes: Vec<Vec<u32>>,
    pad: f32,
    min: IVec3,
    max: IVec3,
}
pub(super) fn field(parts: &[Part], g: Grid) -> Result<Vec<Layer>, String> {
    let mut sources = Vec::new();
    let mut refs = 0usize;
    let nz = g.size.z as usize;
    for (idx, part) in parts.iter().enumerate() {
        let tail = &parts[idx..];
        let pad = 2.
            + tail.iter().map(|p| p.radius).fold(0., f32::max)
            + tail.iter().map(|p| p.radius * 0.25).sum::<f32>();
        let mut planes = vec![Vec::new(); nz];
        let (l, h) = bounds(&part.tris);
        let min = (l - pad).ceil().as_ivec3().max(IVec3::ZERO);
        let max = (h + pad).floor().as_ivec3().min(g.size - IVec3::ONE);
        for (i, &[a, b, c]) in part.tris.iter().enumerate() {
            if (b - a).cross(c - a).length_squared() <= 1e-23 {
                return Err("Degenerate fusion input face".into());
            }
            let lo = (a.z.min(b.z).min(c.z) - pad).ceil() as usize;
            let hi = ((a.z.max(b.z).max(c.z) + pad).floor() as usize).min(nz - 1);
            refs += hi + 1 - lo;
            if refs > 32_000_000 {
                return Err("Too many slice references. Increase cell_m.".into());
            }
            for p in &mut planes[lo..=hi] {
                p.push(i as u32);
            }
        }
        sources.push(Source {
            part,
            planes,
            pad,
            min,
            max,
        });
    }
    let samples = AtomicUsize::new(0);
    let n = g.step[2];
    let width = g.step[1];
    // Bound concurrent scratch space even with large Rayon thread pools.
    let workers = (128_000_000 / (n * 13)).clamp(1, rayon::current_num_threads());
    let groups = (0..workers)
        .into_par_iter()
        .map(|w| {
            let mut sdf = vec![FAR; n];
            let mut owners = vec![0; n];
            let mut d = vec![FAR; n];
            let mut sign = vec![false; n];
            let mut layers = Vec::new();
            for z in (w..nz).step_by(workers) {
                sdf.fill(FAR);
                owners.fill(0);
                for (index, src) in sources.iter().enumerate() {
                    let Source {
                        part,
                        min,
                        max,
                        pad,
                        ..
                    } = *src;
                    if src.planes[z].is_empty() {
                        continue;
                    }
                    let area = min.y as usize * width..(max.y as usize + 1) * width;
                    d[area.clone()].fill(FAR);
                    sign[area].fill(false);
                    for &t in &src.planes[z] {
                        let [a, b, c] = part.tris[t as usize];
                        crossings(a, b, c, g, &mut sign, Some(z as i32));
                        let lo = a.min(b).min(c);
                        let hi = a.max(b).max(c);
                        let dz = (lo.z - z as f32).max(z as f32 - hi.z).max(0.);
                        let r2 = (pad * pad - dz * dz).max(0.);
                        let r = r2.sqrt();
                        let ymin = (lo.y - r).ceil() as usize;
                        let ymax = ((hi.y + r).floor() as usize).min(g.size.y as usize - 1);
                        for y in ymin..=ymax {
                            let dy = (lo.y - y as f32).max(y as f32 - hi.y).max(0.);
                            let half = (r2 - dy * dy).max(0.).sqrt();
                            let left = (lo.x - half).ceil() as usize;
                            let right = ((hi.x + half).floor() as usize).min(width - 1);
                            let row = y * width;
                            for x in left..=right {
                                let v = &mut d[row + x];
                                let dx = (lo.x - x as f32).max(x as f32 - hi.x).max(0.);
                                if dx * dx + dy * dy + dz * dz < *v {
                                    *v = v.min(closest(
                                        Vec3::new(x as f32, y as f32, z as f32),
                                        a,
                                        b,
                                        c,
                                    ));
                                }
                            }
                        }
                    }
                    for y in min.y..=max.y {
                        let mut inside = false;
                        for x in min.x..=max.x {
                            let i = y as usize * width + x as usize;
                            inside ^= sign[i];
                            if !inside && d[i] == FAR {
                                continue;
                            }
                            let b = if inside { -d[i].sqrt() } else { d[i].sqrt() };
                            let a = sdf[i];
                            if b < a {
                                owners[i] = index as u32;
                            }
                            let mut k = part.radius;
                            if let Some((center, r)) = part.joint {
                                let p = Vec3::new(x as f32, y as f32, z as f32);
                                let t = (2. - 2. * p.distance(center) / r).clamp(0., 1.);
                                k = part.base + (k - part.base) * t * t * (3. - 2. * t);
                            }
                            let overlap = (k - (a - b).abs()).max(0.);
                            sdf[i] = a.min(b) - 0.25 * overlap * overlap / k.max(1e-8);
                        }
                        if inside {
                            return Err("Unpaired crossings. Check for open skins.".to_string());
                        }
                    }
                }
                let layer = Layer::pack(g, &sdf, &owners);
                let cost = layer.band.len() + layer.air.len() * 3;
                if samples.fetch_add(cost, Ordering::Relaxed) + cost > 48_000_000 {
                    return Err("Sparse band too large. Increase cell_m.".into());
                }
                layers.push((z, layer));
            }
            Ok(layers)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut layers: Vec<_> = (0..nz).map(|_| Layer::default()).collect();
    for (z, l) in groups.into_iter().flatten() {
        layers[z] = l;
    }
    Ok(layers)
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
fn join(parent: &mut [usize], a: &[Run], b: &[Run], offset: usize) {
    let mut j = 0;
    for x in a {
        while j < b.len() && b[j].end + offset <= x.start {
            j += 1;
        }
        for y in &b[j..] {
            if y.start + offset >= x.end {
                break;
            }
            let u = root(parent, x.id);
            let v = root(parent, y.id);
            parent[u.max(v)] = u.min(v);
        }
    }
}
fn exterior(g: Grid, layers: &mut [Layer]) {
    let mut parent = Vec::new();
    for z in 0..layers.len() {
        for run in &mut layers[z].air {
            run.id = parent.len();
            parent.push(run.id);
        }
        let runs = &layers[z].air;
        join(&mut parent, runs, runs, g.step[1]);
        if z > 0 {
            join(&mut parent, runs, &layers[z - 1].air, 0);
        }
    }
    for l in layers {
        let mut j = 0;
        l.air.retain(|a| {
            if root(&mut parent, a.id) == 0 {
                return true;
            }
            while j < l.band.len() && (l.band[j].0 as usize) < a.end {
                if l.band[j].0 as usize >= a.start {
                    l.band[j].1 = -1.;
                }
                j += 1;
            }
            false
        });
    }
}

pub(super) fn extract(
    g: Grid,
    mut layers: Vec<Layer>,
    mode: Mode,
    planes: feature::Constraints,
) -> Result<Net, String> {
    let [sx, sy, sz] = g.step;
    let offset = [0, sx, sy, sy + sx, sz, sz + sx, sz + sy, sz + sy + sx];
    let corners: [Vec3; 8] =
        std::array::from_fn(|j| Vec3::new((j & 1) as f32, ((j >> 1) & 1) as f32, (j >> 2) as f32));
    let mut d = vec![FAR; sz * 2];
    let mut owners = vec![0; sz * 2];
    // Changes can propagate backwards across slice boundaries. Repeat
    // until no ambiguous face or pair of isolated corners remains.
    let mut dirty = true;
    while dirty {
        dirty = false;
        layers[0].expand(&mut d[..sz], &mut owners[..sz]);
        for z in 0..layers.len() - 1 {
            layers[z + 1].expand(&mut d[sz..], &mut owners[sz..]);
            let mut changed = false;
            for &(idx, _) in &layers[z].band {
                let i = idx as usize;
                if i + sy + 1 >= sz || i % sy == sy - 1 {
                    continue;
                }
                for (a, b) in [(sx, sy), (sy, sz), (sz, sx)] {
                    if (d[i] < 0.) == (d[i + a + b] < 0.)
                        && (d[i] < 0.) != (d[i + a] < 0.)
                        && (d[i] < 0.) != (d[i + b] < 0.)
                    {
                        let (j, k) = if d[i] < 0. {
                            (i + a, i + b)
                        } else {
                            (i, i + a + b)
                        };
                        let v = if d[j] < d[k] { j } else { k };
                        d[v] = -0.05;
                        changed = true;
                    }
                }
                // Opposite isolated corners would give the net vertex two fans.
                // Remove the thinner air channel, or connect the solid corners
                // through their shortest two intermediate axial neighbours.
                let mask = offset
                    .iter()
                    .enumerate()
                    .fold(0u8, |mask, (j, &o)| mask | (((d[i + o] < 0.) as u8) << j));
                if mask.count_ones() == 6 && mask == mask.reverse_bits() {
                    let j = mask.trailing_ones() as usize;
                    let (a, b) = (i + offset[j], i + offset[j ^ 7]);
                    let v = if d[a] < d[b] { a } else { b };
                    d[v] = -0.05;
                    changed = true;
                } else if mask.count_ones() == 2 && mask == mask.reverse_bits() {
                    let j = mask.trailing_zeros() as usize;
                    let a = [1, 2, 4]
                        .into_iter()
                        .min_by(|x, y| d[i + offset[j ^ x]].total_cmp(&d[i + offset[j ^ y]]))
                        .unwrap();
                    let b = [1, 2, 4]
                        .into_iter()
                        .filter(|&b| b != a)
                        .min_by(|x, y| {
                            d[i + offset[j ^ a ^ x]].total_cmp(&d[i + offset[j ^ a ^ y]])
                        })
                        .unwrap();
                    d[i + offset[j ^ a]] = -0.05;
                    d[i + offset[j ^ a ^ b]] = -0.05;
                    changed = true;
                }
            }
            if changed {
                dirty = true;
                layers[z] = Layer::pack(g, &d[..sz], &owners[..sz]);
                layers[z + 1] = Layer::pack(g, &d[sz..], &owners[sz..]);
            }
            d.copy_within(sz.., 0);
            owners.copy_within(sz.., 0);
        }
    }
    exterior(g, &mut layers);
    let samples: usize = layers.iter().map(|l| l.band.len()).sum();
    let mut ids = vec![u32::MAX; sz * 2];
    let mut xyz = Vec::new();
    let mut labels = Vec::new();
    let mut faces = Vec::new();
    let mut neighbors = Vec::new();
    let mut mobility = Vec::new();
    layers[1].expand(&mut d[..sz], &mut owners[..sz]);
    for z in 1..layers.len() - 1 {
        layers[z + 1].expand(&mut d[sz..], &mut owners[sz..]);
        for &(idx, _) in &layers[z].band {
            let i = idx as usize;
            let x = i % sy;
            let y = i / sy;
            if x == 0 || y == 0 || x + 1 >= sy || y + 1 >= g.size.y as usize {
                continue;
            }
            let p = IVec3::new(x as i32, y as i32, z as i32);
            let v = offset.map(|o| d[i + o]);
            if v.iter().all(|t| (*t < 0.) == (v[0] < 0.)) {
                continue;
            }
            let mut point = Vec3::ZERO;
            let mut count = 0;
            let mut near = 0;
            for j in 0..8 {
                if v[j].abs() < v[near].abs() {
                    near = j;
                }
                for bit in [1, 2, 4] {
                    let k = j | bit;
                    if (v[j] < 0.) != (v[k] < 0.) {
                        point += corners[j].lerp(corners[k], v[j] / (v[j] - v[k]));
                        count += 1;
                    }
                }
            }
            if xyz.len() >= 2_000_000 {
                return Err("Too many surface cells".into());
            }
            let id = xyz.len() as u32;
            ids[sz + i] = id;
            let centre = point / count as f32;
            let (q, sharp) = mode.vertex(v, corners, centre, &planes, g.id(p), offset);
            mobility.push(1. - sharp);
            xyz.push(p.as_vec3() + q);
            labels.push(owners[i + offset[near]]);
            for (bit, u, w) in [(1, sy, sz), (2, sz, sx), (4, sx, sy)] {
                if (v[0] < 0.) == (v[bit] < 0.) {
                    continue;
                }
                let mut ring = [id, ids[sz + i - u], ids[sz + i - u - w], ids[sz + i - w]];
                if ring.contains(&u32::MAX) {
                    return Err("Fusion surface clipped".into());
                }
                if v[0] >= 0. {
                    ring.swap(1, 3);
                }
                let [a, b, c, e] = ring;
                faces.extend([[a, b, c], [a, c, e]]);
                neighbors.extend([[a, b], [b, c], [c, e], [e, a]]);
            }
        }
        d.copy_within(sz.., 0);
        owners.copy_within(sz.., 0);
        ids.copy_within(sz.., 0);
        ids[sz..].fill(u32::MAX);
    }
    drop(layers);
    if xyz.is_empty() {
        return Err("No surface, decrease cell_m".into());
    }
    // Relax the quad net, ignoring the arbitrary triangulation diagonal.
    let mut sums = vec![glam::Vec4::ZERO; xyz.len()];
    for _ in 0..3 {
        sums.fill(glam::Vec4::ZERO);
        for &[a, b] in &neighbors {
            sums[a as usize] += xyz[b as usize].extend(1.);
        }
        for ((p, s), &weight) in xyz.iter_mut().zip(&sums).zip(&mobility) {
            *p = p.lerp(s.truncate() / s.w, 0.47 * weight);
        }
    }

    let mut net = Net {
        xyz,
        labels,
        faces,
        stats: serde_json::json!({"grid":g.size.to_array(),"grid_points":g.n,"band_samples":samples,"surface":mode.name(),"refined_edges":0,"hermite_edges":planes.len()}),
    };
    if mode == Mode::Adaptive {
        feature::refine(&mut net)?;
    }
    Ok(net)
}

#[test]
fn compressed_runs_distinguish_a_sealed_void_from_a_through_hole() {
    let g = Grid::new(IVec3::splat(9)).unwrap();
    let mut slices = Vec::new();
    for z in 0..9 {
        let mut d = vec![1.; 81];
        for y in 1..8 {
            for x in 1..8 {
                if z != 0 && z != 8 && !(x == 2 && y == 2) && !(x == 6 && y == 6 && z == 4) {
                    d[y * 9 + x] = -1.;
                }
            }
        }
        slices.push(Layer::pack(g, &d, &[0; 81]));
    }
    exterior(g, &mut slices);
    let mut data = [0.; 81];
    slices[4].expand(&mut data, &mut [0; 81]);
    assert!(data[2 * 9 + 2] > 0.);
    assert!(data[6 * 9 + 6] < 0.);
    assert!(data[0] > 0.);
}
