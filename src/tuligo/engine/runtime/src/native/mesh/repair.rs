use super::*;

#[derive(Default)]
pub(super) struct Changes {
    degenerate: usize,
    duplicates: usize,
    flipped: usize,
    removed: usize,
    filled: usize,
    added: usize,
}
impl Changes {
    pub(super) fn json(&self) -> Value {
        json!({"degenerate":self.degenerate,"duplicates":self.duplicates,
            "flipped":self.flipped,"removed_triangles":self.removed,
            "filled_holes":self.filled,"added_triangles":self.added})
    }
}

pub(super) struct Topology {
    flip: Vec<bool>,
    labels: Vec<usize>,
    sizes: Vec<usize>,
}

impl Mesh {
    // The high bit on a twin marks equal winding. Propagate parity through
    // the dual graph, assigning one component ID per edge-connected shell.
    pub(super) fn topology(&self, stats: &mut Stats) -> Result<Topology> {
        const SAME: u32 = 1 << 31;
        const OPEN: u32 = u32::MAX;
        let mut twins = vec![[OPEN; 3]; self.faces.len()];
        stats.vertices += self.active().iter().filter(|&&b| b).count();
        stats.triangles += self.faces.len();
        let edges = self.edges();
        for run in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            match run {
                [_] => stats.boundary += 1,
                &[(_, _, x), (_, _, y)] => {
                    let a = x / 3;
                    let b = y / 3;
                    let bit = if self.faces[a][x % 3] == self.faces[b][y % 3] {
                        stats.inconsistent += 1;
                        SAME
                    } else {
                        0
                    };
                    twins[a][x % 3] = b as u32 | bit;
                    twins[b][y % 3] = a as u32 | bit;
                }
                _ => return Err(
                    "non-manifold edge with more than two faces; split intersecting shells first"
                        .into(),
                ),
            }
        }
        drop(edges);
        let mut flip = vec![false; self.faces.len()];
        let mut labels = vec![usize::MAX; self.faces.len()];
        let mut sizes = Vec::new();
        let mut queue = Vec::new();
        for root in 0..self.faces.len() {
            if labels[root] != usize::MAX {
                continue;
            }
            let component = sizes.len();
            labels[root] = component;
            queue.clear();
            queue.push(root);
            let origin = self.points[self.faces[root][0] as usize];
            let mut closed = true;
            let mut volume = 0.;
            let mut cursor = 0;
            while cursor < queue.len() {
                let i = queue[cursor];
                cursor += 1;
                let [a, b, c] = self.faces[i].map(|v| self.points[v as usize] - origin);
                volume += a.dot(b.cross(c)) * if flip[i] { -1. } else { 1. };
                for twin in twins[i] {
                    if twin == OPEN {
                        closed = false;
                        continue;
                    }
                    let j = (twin & !SAME) as usize;
                    let expected = flip[i] ^ (twin & SAME != 0);
                    if labels[j] == usize::MAX {
                        labels[j] = component;
                        flip[j] = expected;
                        queue.push(j);
                    } else if flip[j] != expected {
                        return Err("non-orientable mesh".into());
                    }
                }
            }
            let reverse = if closed {
                if volume < 0. {
                    stats.inward += 1;
                }
                volume < 0.
            } else {
                queue.iter().filter(|&&i| flip[i]).count() > queue.len() / 2
            };
            if reverse {
                for &i in &queue {
                    flip[i] = !flip[i];
                }
            }
            sizes.push(queue.len());
        }
        stats.components += sizes.len();
        Ok(Topology {
            flip,
            labels,
            sizes,
        })
    }
    fn orient(&mut self, topology: Topology, changes: &mut Changes, islands: usize) {
        let largest = topology
            .sizes
            .iter()
            .enumerate()
            .max_by_key(|(_, s)| *s)
            .unwrap()
            .0;
        let mut i = 0;
        self.faces.retain_mut(|f| {
            let k = i;
            i += 1;
            let label = topology.labels[k];
            if label != largest && topology.sizes[label] <= islands {
                changes.removed += 1;
                return false;
            }
            if topology.flip[k] {
                f.swap(1, 2);
                changes.flipped += 1;
            }
            true
        });
    }
    pub(super) fn repair(
        &mut self,
        stats: &mut Stats,
        changes: &mut Changes,
        fill: usize,
        islands: usize,
    ) -> Result<()> {
        let old = self.faces.len();
        let mut seen = HashSet::with_capacity(old);
        let mut cleaned = Vec::with_capacity(old);
        for &f in &self.faces {
            if self.normal(f) == V::ZERO {
                changes.degenerate += 1;
                continue;
            }
            let mut key = f;
            key.sort_unstable();
            if !seen.insert(key) {
                changes.duplicates += 1;
                continue;
            }
            cleaned.push(f);
        }
        drop(seen);
        // Raw degree counts include duplicated faces and collapsed edges.
        // Compute them separately only for a primitive that needed cleanup.
        let mut degree = None;
        if cleaned.len() != old {
            let mut boundary = 0;
            let mut nonmanifold = 0;
            let mut inconsistent = 0;
            let edges = self.edges();
            for run in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
                match run {
                    [_] => boundary += 1,
                    &[(_, _, x), (_, _, y)] => {
                        inconsistent +=
                            usize::from(self.faces[x / 3][x % 3] == self.faces[y / 3][y % 3])
                    }
                    _ => nonmanifold += 1,
                }
            }
            degree = Some((
                stats.boundary + boundary,
                stats.nonmanifold + nonmanifold,
                stats.inconsistent + inconsistent,
            ));
        }
        self.faces = cleaned;
        if self.faces.is_empty() {
            return Err("no valid triangles remain in primitive".into());
        }
        stats.triangles += old - self.faces.len();
        stats.vertices += self.points.len() - self.active().iter().filter(|&&b| b).count();
        let topology = self.topology(stats)?;
        if let Some(counts) = degree {
            (stats.boundary, stats.nonmanifold, stats.inconsistent) = counts;
        }
        self.orient(topology, changes, islands);
        if fill > 0 {
            let old = self.faces.len();
            self.fill(fill, changes);
            if old != self.faces.len() {
                let topology = self.topology(&mut Stats::default())?;
                self.orient(topology, changes, 0);
            }
        }
        Ok(())
    }

    // Reverse directed boundary loops. Reject branching boundaries and
    // ambiguous caps instead of joining overlapping sheets or indexing seams.
    fn fill(&mut self, limit: usize, changes: &mut Changes) {
        let edges = self.edges();
        let mut next = HashMap::new();
        let mut starts = vec![];
        let mut adjacent = HashMap::new();
        let mut blocked = HashSet::new();
        let mut incoming = HashSet::new();
        for run in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            if let &[(_, _, x)] = run {
                let f = self.faces[x / 3];
                let (a, b) = (f[(x + 1) % 3], f[x % 3]);
                if next.insert(a, b).is_some() {
                    blocked.insert(a);
                }
                if !incoming.insert(b) {
                    blocked.insert(b);
                }
                starts.push(a);
                adjacent.insert(a, x / 3);
            }
        }
        for start in starts {
            let mut ring = vec![];
            let mut v = start;
            while let Some(w) = next.remove(&v) {
                ring.push(v);
                v = w;
                if v == start {
                    break;
                }
            }
            if v != start
                || !(3..=limit).contains(&ring.len())
                || ring.iter().any(|v| blocked.contains(v))
            {
                continue;
            }
            // A simple convex polygon must lie on the positive side of every edge.
            let p: Vec<_> = ring.iter().map(|&i| self.points[i as usize]).collect();
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            let scale = p.iter().map(|v| v.distance(p[0])).fold(0., f64::max);
            if n == V::ZERO || p.iter().any(|v| n.dot(*v - p[0]).abs() > 0.02 * scale) {
                continue;
            }
            // Reject an outer border of a flat sheet: its cap would overlay the sheet.
            if ring.iter().all(|a| {
                self.normal(self.faces[adjacent[a]])
                    .normalize_or_zero()
                    .dot(n)
                    < -0.999
            }) {
                continue;
            }
            let len = ring.len();
            if (0..len).any(|i| {
                let j = (i + 1) % len;
                (0..len).any(|k| {
                    i != k
                        && j != k
                        && n.dot((p[j] - p[i]).cross(p[k] - p[i])) <= 1e-12 * scale * scale
                })
            }) {
                continue;
            }
            if len == 3 {
                let k = edges
                    .binary_search_by_key(&(ring[0].min(ring[1]), ring[0].max(ring[1])), |e| {
                        (e.0, e.1)
                    })
                    .unwrap();
                if self.faces[edges[k].2 / 3].contains(&ring[2]) {
                    continue;
                }
            }
            if ring[2..len - 1].iter().any(|&i| {
                edges
                    .binary_search_by_key(&(start.min(i), start.max(i)), |e| (e.0, e.1))
                    .is_ok()
            }) {
                continue;
            }
            for pair in ring[1..].windows(2) {
                self.faces.push([start, pair[0], pair[1]]);
            }
            changes.filled += 1;
            changes.added += len - 2;
        }
    }
}
