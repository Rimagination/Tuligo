//! Local XPBD tissue: membrane stretches, across-edge flexion, a bulk volume
//! constraint and a damped elastic foundation. All quantities are in SI units.
use glam::DVec3 as V;
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

pub(super) struct Link {
    a: usize,
    b: usize,
    rest: f64,
    alpha: f64,
    lambda: f64,
}
impl Link {
    pub(super) fn new(a: usize, b: usize, rest: f64, alpha: f64) -> Self {
        Self { a, b, rest, alpha, lambda: 0. }
    }
    pub(super) fn reset(&mut self) {
        self.lambda = 0.;
    }
    pub(super) fn project(&mut self, x: &mut [V], w: &[f64]) {
        let (a, b) = (self.a, self.b);
        let d = x[a] - x[b];
        let len = d.length();
        if len < 1e-12 {
            return;
        }
        let dl = (self.rest - len - self.alpha * self.lambda) / (w[a] + w[b] + self.alpha);
        self.lambda += dl;
        let correction = d * (dl / len);
        x[a] += w[a] * correction;
        x[b] -= w[b] * correction;
    }
}
struct Load {
    curve: Vec<f64>,
    samples: Vec<(usize, V, f64)>,
    sphere: Option<(V, V, f64, f64)>,
}
fn read<T: bytemuck::Pod + bytemuck::Zeroable>(
    reader: &mut impl Read,
    n: usize,
) -> Result<Vec<T>, String> {
    let mut data = vec![T::zeroed(); n];
    reader
        .read_exact(bytemuck::cast_slice_mut(&mut data))
        .map_err(|e| e.to_string())?;
    Ok(data)
}
fn scalar(v: &Value) -> Result<f64, String> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "Invalid solver parameter".to_string())
}
fn vector(v: &Value) -> Result<V, String> {
    Ok(V::new(scalar(&v[0])?, scalar(&v[1])?, scalar(&v[2])?))
}
fn volume(x: &[V], tri: &[[usize; 3]], grad: &mut [V]) -> f64 {
    let mut vol = 0.;
    for &[a, b, c] in tri {
        let (p, q, r) = (x[a], x[b], x[c]);
        let n = q.cross(r) / 6.;
        vol += p.dot(n);
        grad[a] += n;
        grad[b] += r.cross(p) / 6.;
        grad[c] += p.cross(q) / 6.;
    }
    vol
}

// The omitted, fixed faces cancel from the volume difference. Treat each
// disconnected patch separately so a shoulder crease cannot inflate a hand.
#[derive(Default)]
struct Patch {
    faces: Vec<[usize; 3]>,
    vertices: Vec<usize>,
    initial: f64,
}
fn patches(rest: &[V], tri: Vec<[usize; 3]>) -> Vec<Patch> {
    let mut parent: Vec<_> = (0..rest.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for &[a, b, c] in &tri {
        let r = root(&mut parent, a);
        for i in [b, c] {
            let j = root(&mut parent, i);
            parent[j] = r;
        }
    }
    let mut groups = std::collections::BTreeMap::<usize, Patch>::new();
    for i in 0..rest.len() {
        // Path halving alone may leave a vertex pointing to an intermediate node.
        parent[i] = root(&mut parent, i);
        groups
            .entry(parent[i])
            .or_default()
            .vertices
            .push(i);
    }
    for f in tri {
        groups.get_mut(&parent[f[0]]).unwrap().faces.push(f);
    }
    let mut grad = vec![V::ZERO; rest.len()];
    groups
        .into_values()
        .map(|mut patch| {
            patch.initial = volume(rest, &patch.faces, &mut grad);
            patch
        })
        .collect()
}

#[test]
fn separates_patches_with_deep_parent_chains() {
    let faces = vec![[0, 1, 2], [3, 2, 1], [4, 3, 2], [5, 4, 3], [6, 7, 8]];
    let groups = patches(&[V::ZERO; 9], faces);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].vertices.len(), 6);
    assert_eq!(groups[0].faces.len(), 4);
    assert_eq!(groups[1].faces.len(), 1);
}

pub fn run() -> Result<(), String> {
    let mut reader = io::stdin().lock();
    let mut header = String::new();
    reader.read_line(&mut header).map_err(|e| e.to_string())?;
    let cfg: Value = serde_json::from_str(&header).map_err(|e| e.to_string())?;
    let count = |key: &str, limit: usize| {
        cfg[key]
            .as_u64()
            .map(|v| v as usize)
            .filter(|v| *v > 0 && *v <= limit)
            .ok_or_else(|| format!("Invalid {key}"))
    };
    let n = count("nodes", 500000)?;
    let nf = count("faces", 1200000)?;
    let steps = count("steps", 2400)?;
    let iters = count("iterations", 32)?;
    let dt = scalar(&cfg["dt_s"])?;
    let density = scalar(&cfg["density_kg_m2"])?;
    let k = scalar(&cfg["foundation_n_m3"])?;
    let damp = (-dt * scalar(&cfg["damping_s"])?).exp();
    let stretch = 1. / (dt * dt * scalar(&cfg["stretch_n_m"])?);
    let bend = 1. / (dt * dt * scalar(&cfg["bend_n_m"])?);
    let frames = cfg["frames"].as_array().ok_or("Expected output frames")?;
    let particles = read::<[f64; 5]>(&mut reader, n)?;
    let rest: Vec<V> = particles.iter().map(|p| V::new(p[0], p[1], p[2])).collect();
    let area: Vec<f64> = particles.iter().map(|p| p[3]).collect();
    let w: Vec<f64> = particles.iter().map(|p| p[4] / (p[3] * density)).collect();
    let tri: Vec<_> = read::<[u32; 3]>(&mut reader, nf)?
        .into_iter()
        .map(|t| t.map(|j| j as usize))
        .collect();
    let mut edges = Vec::with_capacity(3 * nf);
    for t in &tri {
        if t.iter().any(|i| *i >= n) {
            return Err("Invalid face index".into());
        }
        for j in 0..3 {
            let (a, b) = (t[j], t[(j + 1) % 3]);
            edges.push((a.min(b), a.max(b), t[(j + 2) % 3]));
        }
    }
    edges.sort_unstable();
    let mut links = Vec::new();
    let mut add = |a: usize, b: usize, alpha: f64| {
        if w[a] + w[b] > 0. {
            links.push(Link {
                a,
                b,
                rest: rest[a].distance(rest[b]),
                alpha,
                lambda: 0.,
            });
        }
    };
    for (j, &(a, b, c)) in edges.iter().enumerate() {
        if j > 0 && (edges[j - 1].0, edges[j - 1].1) == (a, b) {
            add(c, edges[j - 1].2, bend);
        } else {
            add(a, b, stretch);
        }
    }
    let mut loads = Vec::new();
    for load in cfg["loads"].as_array().ok_or("Expected loads")? {
        let curve = load["curve"]
            .as_array()
            .ok_or("Expected load curve")?
            .iter()
            .map(scalar)
            .collect::<Result<Vec<_>, _>>()?;
        if curve.len() != steps {
            return Err("Wrong number of time samples".into());
        }
        let mut samples = Vec::new();
        let sphere = if load["type"] == "press" {
            Some((
                vector(&load["point_m"])?,
                vector(&load["direction"])?.normalize(),
                scalar(&load["radius_m"])?,
                scalar(&load["depth_m"])?,
            ))
        } else {
            let m = load["count"].as_u64().ok_or("Missing attachments")? as usize;
            if m > n {
                return Err("Too many attachments".into());
            }
            for a in read::<[f64; 5]>(&mut reader, m)? {
                let j = a[0] as usize;
                if j >= n {
                    return Err("Invalid guide vertex".into());
                }
                samples.push((j, V::new(a[1], a[2], a[3]), a[4]));
            }
            None
        };
        loads.push(Load {
            curve,
            samples,
            sphere,
        });
    }
    let mut x = rest.clone();
    let mut velocity = vec![V::ZERO; n];
    let mut grad = velocity.clone();
    let patches = patches(&rest, tri);
    let mut out = io::stdout().lock();
    for step in 1..=steps {
        let before = x.clone();
        for j in 0..n {
            if w[j] > 0. {
                x[j] += velocity[j] * (dt * damp);
            }
        }
        let mut target = rest.clone();
        let mut stiffness: Vec<_> = area.iter().map(|a| a * k).collect();
        let mut impulses = vec![V::ZERO; n];
        for load in &loads {
            let value = load.curve[step - 1];
            if value <= 0. {
                continue;
            }
            for &(j, delta, spring) in &load.samples {
                let strength = value * spring;
                target[j] = target[j].lerp(
                    rest[j] + delta * value,
                    strength / (stiffness[j] + strength),
                );
                stiffness[j] += strength;
            }
        }
        for l in &mut links {
            l.lambda = 0.;
        }
        for it in 0..iters {
            if it % 2 == 0 {
                for link in &mut links {
                    link.project(&mut x, &w);
                }
            } else {
                for link in links.iter_mut().rev() {
                    link.project(&mut x, &w);
                }
            }
            for j in 0..n {
                if w[j] == 0. {
                    continue;
                }
                let alpha = 1. / (dt * dt * stiffness[j]);
                let dl = (target[j] - x[j] - alpha * impulses[j]) / (w[j] + alpha);
                impulses[j] += dl;
                x[j] += w[j] * dl;
            }
            grad.fill(V::ZERO);
            for patch in &patches {
                let dv = volume(&x, &patch.faces, &mut grad) - patch.initial;
                let denom: f64 = patch
                    .vertices
                    .iter()
                    .map(|&j| w[j] * grad[j].length_squared())
                    .sum();
                if denom > 1e-20 {
                    for &j in &patch.vertices {
                        x[j] -= grad[j] * (dv * w[j] / denom);
                    }
                }
            }
            for load in &loads {
                let value = load.curve[step - 1];
                if value <= 0. {
                    continue;
                }
                if let Some((p, axis, r, depth)) = load.sphere {
                    let center = p + axis * (value * depth - r);
                    for j in 0..n {
                        if w[j] == 0. {
                            continue;
                        }
                        let d = x[j] - center;
                        let len = d.length();
                        if len < r {
                            x[j] = center + d.normalize_or(axis) * r;
                        }
                    }
                }
            }
        }
        for j in 0..n {
            velocity[j] = (x[j] - before[j]) / dt;
        }
        if frames.iter().any(|s| s.as_u64() == Some(step as u64)) {
            let result: Vec<_> = x.iter().map(|p| p.to_array()).collect();
            out.write_all(bytemuck::cast_slice(&result))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
