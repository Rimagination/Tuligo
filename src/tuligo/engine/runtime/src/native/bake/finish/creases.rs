//! Physical edge distance within a primitive. Ignore UV and normal splits,
//! smooth tessellation, and open borders with no adjacent face.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Edge {
    a: Vec3,
    b: Vec3,
    bend: f32,
}
struct Node {
    lo: Vec3,
    hi: Vec3,
    data: Branch,
}
enum Branch {
    Pair(Box<[Node; 2]>),
    Leaf(Box<[Edge]>),
}
impl Node {
    fn new(edges: &mut [Edge]) -> Self {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for e in edges.iter() {
            lo = lo.min(e.a).min(e.b);
            hi = hi.max(e.a).max(e.b);
        }
        let data = if edges.len() <= 8 {
            Branch::Leaf(edges.to_vec().into_boxed_slice())
        } else {
            let span = hi - lo;
            let axis = if span.x >= span.y && span.x >= span.z {
                0
            } else if span.y >= span.z {
                1
            } else {
                2
            };
            let center = |e: &Edge| e.a[axis] + e.b[axis];
            let mid = edges.len() / 2;
            edges.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
            let (a, b) = edges.split_at_mut(mid);
            Branch::Pair(Box::new([Node::new(a), Node::new(b)]))
        };
        Self { lo, hi, data }
    }
    fn query(&self, p: Vec3, width: f32, mask: &mut Vec2) {
        if p.distance_squared(p.clamp(self.lo, self.hi)) >= width * width {
            return;
        }
        match &self.data {
            Branch::Pair(pair) => {
                for child in pair.iter() {
                    child.query(p, width, mask)
                }
            }
            Branch::Leaf(edges) => {
                for e in edges {
                    let dir = e.b - e.a;
                    let t = ((p - e.a).dot(dir) / dir.length_squared()).clamp(0., 1.);
                    let d = p.distance(e.a + t * dir);
                    if d < width {
                        let u = 1. - d / width;
                        let channel = usize::from(e.bend < 0.);
                        mask[channel] = mask[channel].max(e.bend.abs() * u * u * (3. - 2. * u));
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Creases {
    trees: HashMap<usize, Node>,
    pub count: usize,
}
impl Creases {
    pub fn new(tris: &[Tri], enabled: impl Fn(usize) -> bool) -> Self {
        let mut out = Self::default();
        let key = |p: Vec3| p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() });
        for group in tris.chunk_by(|a, b| a.group == b.group) {
            if !enabled(group[0].mat) {
                continue;
            }
            let mut pending: HashMap<_, Vec3> = HashMap::new();
            let mut edges = Vec::new();
            for face in group {
                let [a, b, c] = face.p;
                let Some(mut normal) = (b - a).cross(c - a).try_normalize() else {
                    continue;
                };
                if normal.dot(face.n.iter().copied().sum()) < 0. {
                    normal = -normal
                }
                for i in 0..3 {
                    let (a, b, c) = (face.p[i], face.p[(i + 1) % 3], face.p[(i + 2) % 3]);
                    let (s, t) = (key(a), key(b));
                    if let Some(other) = pending.remove(&(t, s)) {
                        let cosine = normal.dot(other);
                        if cosine > 0.90 || cosine < -0.98 {
                            continue;
                        }
                        let amount = ((0.90 - cosine) / 0.76).clamp(0., 1.);
                        let bend = if other.dot(c - a) < 0. {
                            amount
                        } else {
                            -amount
                        };
                        edges.push(Edge { a, b, bend });
                    } else {
                        pending.insert((s, t), normal);
                    }
                }
            }
            if !edges.is_empty() {
                out.count += edges.len();
                out.trees.insert(group[0].group, Node::new(&mut edges));
            }
        }
        out
    }
    pub fn sample(&self, group: usize, p: Vec3, width: f32) -> Vec2 {
        let mut mask = Vec2::ZERO;
        if let Some(tree) = self.trees.get(&group) {
            tree.query(p, width, &mut mask)
        }
        mask
    }
}
