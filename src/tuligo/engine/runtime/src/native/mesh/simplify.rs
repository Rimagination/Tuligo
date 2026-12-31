//! Endpoint quadric decimation. Disjoint one-ring collapses can be committed
//! together, leaving split normals, material boundaries and UV seams intact.
use super::*;
use glam::DVec2;

#[derive(Clone, Copy, Default)]
pub(super) struct Quadric([f64; 10]);
impl Quadric {
    fn add(&mut self, other: Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
    }
    fn plane(p: V, n: V) -> Self {
        let [x, y, z] = n.to_array();
        let d = -n.dot(p);
        Self([
            x * x,
            y * y,
            z * z,
            d * d,
            2. * x * y,
            2. * x * z,
            2. * x * d,
            2. * y * z,
            2. * y * d,
            2. * z * d,
        ])
    }
    fn eval(&self, p: V) -> f64 {
        let [a, b, c, d, e, f, g, h, i, j] = self.0;
        let [x, y, z] = p.to_array();
        (x * (a * x + e * y + f * z + g) + y * (b * y + h * z + i) + z * (c * z + j) + d).max(0.)
    }
}
fn uv_area(st: &Stream, f: Face) -> f64 {
    let [a, b, c] = f.map(|i| {
        let p = st.at(i);
        DVec2::new(p[0] as f64, p[1] as f64)
    });
    (b - a).perp_dot(c - a)
}
impl Mesh {
    pub(super) fn quadrics(&self) -> Vec<Quadric> {
        let mut q = vec![Quadric::default(); self.points.len()];
        for &f in &self.faces {
            let plane = Quadric::plane(
                self.points[f[0] as usize],
                self.normal(f).normalize_or_zero(),
            );
            for i in f {
                q[i as usize].add(plane);
            }
        }
        q
    }

    // Manifold link test plus local face/UV inversion tests. The opposite
    // edge of a tetrahedron must not become a pair of duplicate triangles.
    fn legal(&self, src: u32, dst: u32, incident: &[Vec<u32>], uv: &[&Stream]) -> bool {
        let from = &incident[src as usize];
        let to = &incident[dst as usize];
        for &index in from {
            let f = self.faces[index as usize];
            if f.contains(&dst) {
                continue;
            }
            let [a, b] = match f {
                [v, a, b] if v == src => [a, b],
                [a, v, b] if v == src => [a, b],
                [a, b, _] => [a, b],
            };
            for &other in to {
                let t = self.faces[other as usize];
                let (x, y) = (t.contains(&a), t.contains(&b));
                if x && y {
                    return false;
                }
                // Shared neighbor must be one of the two opposite vertices.
                if x || y {
                    let shared = if x { a } else { b };
                    if !from.iter().any(|&k| {
                        let g = self.faces[k as usize];
                        g.contains(&dst) && g.contains(&shared)
                    }) {
                        return false;
                    }
                }
            }
            let next = f.map(|i| if i == src { dst } else { i });
            let n = self.normal(f);
            let m = self.normal(next);
            if n.dot(m) <= 0.35 * n.length() * m.length()
                || m.length_squared() < n.length_squared() * 1e-6
            {
                return false;
            }
            for &st in uv {
                let area = uv_area(st, f);
                if area != 0. && uv_area(st, next) * area <= 0. {
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn simplify(&mut self, q: &mut [Quadric], goal: usize) {
        self.simplify_surface(q, goal, true);
    }

    // Bark is a smooth organic surface. Individual facets on thin branches
    // may have a large dihedral angle without being intentional creases.
    pub(super) fn simplify_surface(
        &mut self,
        q: &mut [Quadric],
        goal: usize,
        preserve_creases: bool,
    ) {
        let n = self.points.len();
        let labels = self.attrs.get("_TULIGO_PART");
        let uv: Vec<_> = self
            .attrs
            .iter()
            .filter(|(k, _)| k.starts_with("TEXCOORD_"))
            .map(|(_, v)| v)
            .collect();
        let mut incident = vec![Vec::new(); n];
        let mut lock = vec![false; n];
        let mut remap = vec![0u32; n];
        let mut candidates = Vec::new();
        // Bounded even for adversarial inputs dominated by high-valence fans.
        for _ in 0..64 {
            if self.faces.len() <= goal + 1 {
                break;
            }
            candidates.clear();
            lock.fill(false);
            for (i, row) in incident.iter_mut().enumerate() {
                row.clear();
                remap[i] = i as u32;
            }
            for (i, f) in self.faces.iter().enumerate() {
                for &v in f {
                    incident[v as usize].push(i as u32);
                }
            }
            let edges = self.edges();
            for run in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
                let (a, b, _) = run[0];
                let hard = match run {
                    &[(_, _, i), (_, _, j)] => {
                        let u = self.normal(self.faces[i / 3]);
                        let v = self.normal(self.faces[j / 3]);
                        preserve_creases && u.dot(v) < 0.5 * u.length() * v.length()
                    }
                    _ => true,
                };
                if hard || labels.is_some_and(|s| s.at(a) != s.at(b)) {
                    lock[a as usize] = true;
                    lock[b as usize] = true;
                }
            }
            for (i, row) in incident.iter().enumerate() {
                if row.len() > 128 {
                    lock[i] = true;
                }
            }
            for run in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
                let (a, b, _) = run[0];
                let (i, j) = (a as usize, b as usize);
                if lock[i] || lock[j] {
                    continue;
                }
                let mut total = q[i];
                total.add(q[j]);
                let (pa, pb) = (self.points[i], self.points[j]);
                let (ca, cb) = (total.eval(pa), total.eval(pb));
                let tie = pa.distance_squared(pb) * 1e-10;
                let (src, dst) = if ca < cb { (b, a) } else { (a, b) };
                candidates.push((ca.min(cb) + tie, src, dst));
            }
            drop(edges);
            let by_cost = |a: &(f64, u32, u32), b: &(f64, u32, u32)| {
                a.0.total_cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            };
            if candidates.len() > 100_000 {
                candidates.par_sort_unstable_by(by_cost);
            } else {
                candidates.sort_unstable_by(by_cost);
            }
            let mut remaining = self.faces.len();
            for &(cost, a, b) in &candidates {
                if remaining <= goal + 1 {
                    break;
                }
                if !cost.is_finite() || lock[a as usize] || lock[b as usize] {
                    continue;
                }
                let (src, dst) = if self.legal(a, b, &incident, &uv) {
                    (a, b)
                } else if self.legal(b, a, &incident, &uv) {
                    (b, a)
                } else {
                    continue;
                };
                let (i, j) = (src as usize, dst as usize);
                remap[i] = dst;
                let other = q[i];
                q[j].add(other);
                remaining -= 2;
                for &k in incident[i].iter().chain(&incident[j]) {
                    for v in self.faces[k as usize] {
                        lock[v as usize] = true;
                    }
                }
            }
            if remaining == self.faces.len() {
                break;
            }
            self.faces.retain_mut(|t| {
                *t = t.map(|v| remap[v as usize]);
                t[0] != t[1] && t[1] != t[2] && t[0] != t[2]
            });
        }
    }
}
