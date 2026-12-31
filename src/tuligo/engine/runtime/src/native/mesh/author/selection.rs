//! Indices address the input of a modifier. Keep the render seams, but use
//! coincident positions for connectivity within this one material primitive.
use super::*;

pub(super) type Edge = [u32; 2];
pub(super) fn edge(a: u32, b: u32) -> Edge {
    [a.min(b), a.max(b)]
}
pub(super) fn sides([a, b, c]: Face) -> [Edge; 3] {
    [[a, b], [b, c], [c, a]]
}
pub(super) fn weld(m: &Mesh) -> Vec<u32> {
    let mut map = HashMap::with_capacity(m.points.len());
    m.points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let k = p
                .as_vec3()
                .to_array()
                .map(|v| if v == 0. { 0 } else { v.to_bits() });
            *map.entry(k).or_insert(i as u32)
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Selection {
    pub vertices: BTreeSet<u32>,
    pub faces: BTreeSet<usize>,
    pub edges: BTreeSet<Edge>,
}

fn ray(m: &Mesh, v: &Value) -> Result<(usize, V)> {
    let [o, d] = pair(v)?;
    let d = d.try_normalize().ok_or("Zero ray direction")?;
    let mut hit = None;
    let mut depth = f64::INFINITY;
    for (i, &f) in m.faces.iter().enumerate() {
        let [a, b, c] = f.map(|j| m.points[j as usize]);
        let (u, w) = (b - a, c - a);
        let h = d.cross(w);
        let det = u.dot(h);
        if det.abs() < 1e-18 {
            continue;
        }
        let t = o - a;
        let q = t.cross(u);
        let (x, y) = (t.dot(h) / det, d.dot(q) / det);
        if x >= 0. && y >= 0. && x + y <= 1. {
            let z = w.dot(q) / det;
            if z > 0. && z < depth {
                depth = z;
                hit = Some((i, o + z * d));
            }
        }
    }
    hit.ok_or_else(|| "Ray missed this primitive".into())
}
fn planar(m: &Mesh, seed: usize, ids: &[u32]) -> Result<BTreeSet<usize>> {
    let f = m.faces.get(seed).ok_or("Unknown seed face")?;
    let n = m.normal(*f).try_normalize().ok_or("Degenerate seed")?;
    let mut graph: HashMap<Edge, Vec<usize>> = HashMap::new();
    for (i, &face) in m.faces.iter().enumerate() {
        if n.dot(m.normal(face).normalize_or_zero()) < 1. - 1e-8 {
            continue;
        }
        for [a, b] in sides(face.map(|x| ids[x as usize])) {
            graph.entry(edge(a, b)).or_default().push(i)
        }
    }
    let mut stack = vec![seed];
    let mut out = BTreeSet::new();
    while let Some(i) = stack.pop() {
        if !out.insert(i) {
            continue;
        }
        for [a, b] in sides(m.faces[i].map(|x| ids[x as usize])) {
            if let Some(neighbors) = graph.remove(&edge(a, b)) {
                stack.extend(neighbors)
            }
        }
    }
    Ok(out)
}
impl Selection {
    pub fn read(m: &Mesh, spec: &Value, ids: &[u32]) -> Result<Self> {
        let obj = spec.as_object().ok_or("Expected select object")?;
        let mut out = Self::default();
        let fields = [
            "faces", "vertices", "edges", "plane", "box", "normal", "all", "ray",
        ];
        let mut which = fields.iter().filter(|&&k| obj.contains_key(k));
        let k = *which.next().ok_or("Missing selection")?;
        if which.next().is_some() {
            return Err("Specify one selection type".into());
        }
        let arg = &spec[k];
        let index = |v: &Value, max: usize| {
            v.as_u64()
                .filter(|&x| x < max as u64)
                .map(|x| x as usize)
                .ok_or("Component index out of range")
        };
        let vertex = |v: &Value| index(v, m.points.len()).map(|i| i as u32);
        let list = || arg.as_array().ok_or("Expected component list");
        let mut keys = vec![k];
        match k {
            "all" if arg == true => out.faces.extend(0..m.faces.len()),
            "faces" => {
                for v in list()? {
                    out.faces.insert(index(v, m.faces.len())?);
                }
            }
            "vertices" => {
                for v in list()? {
                    out.vertices.insert(vertex(v)?);
                }
            }
            "edges" => {
                for v in list()? {
                    let e = v
                        .as_array()
                        .filter(|a| a.len() == 2)
                        .ok_or("Expected pairs of vertex indices")?;
                    let [a, b] = [vertex(&e[0])?, vertex(&e[1])?];
                    out.edges.insert(edge(ids[a as usize], ids[b as usize]));
                }
                let mut missing = out.edges.clone();
                for &f in &m.faces {
                    for [a, b] in sides(f.map(|i| ids[i as usize])) {
                        missing.remove(&edge(a, b));
                    }
                }
                if !missing.is_empty() {
                    return Err("Unknown edge".into());
                }
                out.vertices.extend(out.edges.iter().flatten().copied());
            }
            "plane" => out.faces = planar(m, index(arg, m.faces.len())?, ids)?,
            "normal" => {
                keys.push("angle_deg");
                let dir = vec3(arg)?.try_normalize().ok_or("Zero normal")?;
                let limit = optional(spec, "angle_deg", 0.1, 0., 180.)?
                    .to_radians()
                    .cos();
                for (i, &f) in m.faces.iter().enumerate() {
                    if m.normal(f).normalize_or_zero().dot(dir) >= limit - 1e-12 {
                        out.faces.insert(i);
                    }
                }
            }
            "box" => {
                keys.push("domain");
                let [a, b] = pair(arg)?;
                let (lo, hi) = (a.min(b), a.max(b));
                let inside = |p: V| p.cmpge(lo).all() && p.cmple(hi).all();
                match spec.get("domain").map_or(Some("face"), Value::as_str) {
                    Some("face") => {
                        for (i, &f) in m.faces.iter().enumerate() {
                            let [a, b, c] = f.map(|x| m.points[x as usize]);
                            if inside((a + b + c) / 3.) {
                                out.faces.insert(i);
                            }
                        }
                    }
                    Some("vertex") => {
                        for (i, &p) in m.points.iter().enumerate() {
                            if inside(p) {
                                out.vertices.insert(i as u32);
                            }
                        }
                    }
                    _ => return Err("Box domain must be face or vertex".into()),
                }
            }
            "ray" => {
                keys.push("domain");
                let (i, p) = ray(m, arg)?;
                let face = m.faces[i];
                let pos = |j: u32| m.points[j as usize];
                match spec.get("domain").map_or(Some("face"), Value::as_str) {
                    Some("face") => {
                        out.faces.insert(i);
                    }
                    Some("plane") => out.faces = planar(m, i, ids)?,
                    Some("vertex") => {
                        let v = face
                            .into_iter()
                            .min_by(|&a, &b| {
                                pos(a)
                                    .distance_squared(p)
                                    .total_cmp(&pos(b).distance_squared(p))
                            })
                            .unwrap();
                        out.vertices.insert(v);
                    }
                    Some("edge") => {
                        let distance = |[a, b]: Edge| {
                            let v = pos(b) - pos(a);
                            p.distance_squared(
                                pos(a)
                                    + v * ((p - pos(a)).dot(v) / v.length_squared()).clamp(0., 1.),
                            )
                        };
                        let [a, b] = sides(face)
                            .into_iter()
                            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
                            .unwrap();
                        out.edges.insert(edge(ids[a as usize], ids[b as usize]));
                        out.vertices.extend([a, b]);
                    }
                    _ => return Err("Ray domain must be face, plane, vertex or edge".into()),
                }
            }
            _ => return Err("Invalid selection".into()),
        }
        fields_only(spec, &keys)?;
        for &i in &out.faces {
            out.vertices.extend(m.faces[i]);
        }
        let groups: HashSet<_> = out.vertices.iter().map(|&i| ids[i as usize]).collect();
        out.vertices.clear();
        for (i, used) in m.active().into_iter().enumerate() {
            if used && groups.contains(&ids[i]) {
                out.vertices.insert(i as u32);
            }
        }
        if out.vertices.is_empty() {
            return Err("Selection is empty".into());
        }
        Ok(out)
    }
    pub fn report(&self, m: &Mesh) -> Value {
        let (mut lo, mut hi) = (V::splat(f64::INFINITY), V::splat(f64::NEG_INFINITY));
        for &v in &self.vertices {
            let p = zup(m.points[v as usize]);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        json!({"vertices":self.vertices.len(),"faces":self.faces.len(),"edges":self.edges.len(),
             "vertex_ids":self.vertices.iter().take(64).collect::<Vec<_>>(),
             "face_ids":self.faces.iter().take(64).collect::<Vec<_>>(),
             "edge_ids":self.edges.iter().take(64).collect::<Vec<_>>(),
             "min_m":lo.to_array(),"max_m":hi.to_array()})
    }
}
