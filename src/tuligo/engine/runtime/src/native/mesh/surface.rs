//! Shared indexed mesh used by native editing and offline asset baking.
use glam::DVec3 as V;
use rayon::prelude::ParallelSliceMut;
use std::collections::BTreeMap;

pub(super) type Face = [u32; 3];
#[derive(Clone, Default)]
pub(super) struct Mesh {
    pub(super) points: Vec<V>,
    pub(super) attrs: BTreeMap<String, Stream>,
    pub(super) faces: Vec<Face>,
}
#[derive(Clone)]
pub(super) struct Stream {
    pub(super) dim: usize,
    pub(super) data: Vec<f32>,
}
impl Stream {
    pub(super) fn at(&self, i: u32) -> &[f32] {
        let k = i as usize * self.dim;
        &self.data[k..k + self.dim]
    }
}
impl Mesh {
    pub(super) fn normal(&self, f: Face) -> V {
        let [a, b, c] = f.map(|i| self.points[i as usize]);
        (b - a).cross(c - a)
    }
    pub(super) fn active(&self) -> Vec<bool> {
        let mut used = vec![false; self.points.len()];
        for &i in self.faces.iter().flatten() {
            used[i as usize] = true;
        }
        used
    }
    // Each sorted edge record also stores the originating half-edge.
    pub(super) fn edges(&self) -> Vec<(u32, u32, usize)> {
        let mut edges = Vec::with_capacity(3 * self.faces.len());
        for (i, f) in self.faces.iter().enumerate() {
            for j in 0..3 {
                let (a, b) = (f[j], f[(j + 1) % 3]);
                edges.push((a.min(b), a.max(b), 3 * i + j));
            }
        }
        if edges.len() > 100_000 {
            edges.par_sort_unstable();
        } else {
            edges.sort_unstable();
        }
        edges
    }
}
