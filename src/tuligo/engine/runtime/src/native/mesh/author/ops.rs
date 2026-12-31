//! Constructive edits preserve face slots when the corresponding cap survives.
//! Positions use glTF axes internally, typed commands use local Z-up metres.
use super::*;
use selection::{edge, sides, weld, Edge, Selection};

pub(super) fn size(m: &Mesh) -> usize {
    m.points.len() * std::mem::size_of::<V>()
        + m.faces.len() * 12
        + m.attrs.values().map(|s| s.data.len() * 4).sum::<usize>()
}
fn check_size(points: usize, faces: usize) -> Result<()> {
    if points > 4_000_000 || faces > 6_000_000 {
        return Err("Edit exceeds mesh size limit".into());
    }
    Ok(())
}
fn vertex(m: &mut Mesh, src: u32, p: V, uv: Option<[f32; 2]>) -> u32 {
    let id = m.points.len() as u32;
    m.points.push(p);
    for (name, a) in &mut m.attrs {
        if name.starts_with("TEXCOORD_") {
            if let Some(st) = uv {
                a.data.extend(st);
                continue;
            }
        }
        let j = src as usize * a.dim;
        a.data.extend_from_within(j..j + a.dim);
    }
    id
}
fn midpoint(m: &mut Mesh, a: u32, b: u32) -> Result<u32> {
    let id = m.points.len() as u32;
    m.points
        .push((m.points[a as usize] + m.points[b as usize]) * 0.5);
    for (name, s) in &mut m.attrs {
        if name == "_TULIGO_PART" && s.at(a) != s.at(b) {
            return Err("Cannot interpolate distinct part IDs".into());
        }
        for j in 0..s.dim {
            let x = s.at(a)[j];
            let y = s.at(b)[j];
            s.data.push(if name == "TANGENT" && j == 3 {
                x
            } else {
                x * 0.5 + y * 0.5
            });
        }
    }
    Ok(id)
}
fn split(m: &mut Mesh, sel: &Selection, ids: &[u32]) -> Result<()> {
    let mut edges = sel.edges.clone();
    for &i in &sel.faces {
        for [a, b] in sides(m.faces[i].map(|x| ids[x as usize])) {
            edges.insert(edge(a, b));
        }
    }
    if edges.is_empty() {
        return Err("Select edges or faces to subdivide".into());
    }
    let mut cache = HashMap::new();
    let mut extra = Vec::new();
    let n = m.faces.len();
    for i in 0..n {
        let f = m.faces[i];
        let mut mid = [None; 3];
        for (j, [a, b]) in sides(f).into_iter().enumerate() {
            if edges.contains(&edge(ids[a as usize], ids[b as usize])) {
                let key = edge(a, b);
                mid[j] = Some(*match cache.entry(key) {
                    std::collections::hash_map::Entry::Vacant(v) => v.insert(midpoint(m, a, b)?),
                    std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
                });
            }
        }
        check_size(m.points.len(), n + extra.len() + 3)?;
        if let [Some(x), Some(y), Some(z)] = mid {
            let [a, b, c] = f;
            m.faces[i] = [a, x, z];
            extra.extend([[b, y, x], [c, z, y], [x, y, z]]);
        } else if let Some(j) = (0..3).find(|&j| mid[j].is_some() && mid[(j + 2) % 3].is_none()) {
            let (a, b, c) = (f[j], f[(j + 1) % 3], f[(j + 2) % 3]);
            let x = mid[j].unwrap();
            m.faces[i] = [a, x, c];
            if let Some(y) = mid[(j + 1) % 3] {
                extra.extend([[x, b, y], [x, y, c]])
            } else {
                extra.push([x, b, c]);
            }
        }
    }
    m.faces.extend(extra);
    Ok(())
}

// A selected planar patch may span triangles and UV seams. Cancel all
// internal half-edges. Pinched rims and inconsistent orientations are errors.
fn rim(m: &Mesh, faces: &BTreeSet<usize>, ids: &[u32]) -> Result<(V, Vec<Edge>)> {
    let first = *faces.first().ok_or("Select a planar face region")?;
    let n = m
        .normal(m.faces[first])
        .try_normalize()
        .ok_or("Degenerate face")?;
    let p = m.points[m.faces[first][0] as usize];
    let mut edges = BTreeMap::new();
    for &i in faces {
        let f = m.faces[i];
        if n.dot(m.normal(f).normalize_or_zero()) < 1. - 1e-7
            || f.iter()
                .any(|&x| n.dot(m.points[x as usize] - p).abs() > 1e-6)
        {
            return Err("Use a coplanar, consistently oriented selection".into());
        }
        for [a, b] in sides(f) {
            let (x, y) = (ids[a as usize], ids[b as usize]);
            if x == y {
                return Err("Zero length edge".into());
            }
            let slot = edges.entry(edge(x, y)).or_insert((0usize, [a, b]));
            slot.0 += 1;
            if slot.0 > 2 || (slot.0 == 2 && ids[slot.1[0] as usize] == x) {
                return Err("Inconsistent selected edges".into());
            }
        }
    }
    let mut boundary = Vec::new();
    let (mut start, mut end) = (BTreeSet::new(), BTreeSet::new());
    for (count, [a, b]) in edges.into_values() {
        if count == 1 {
            if !start.insert(ids[a as usize]) || !end.insert(ids[b as usize]) {
                return Err("Pinched boundary".into());
            }
            boundary.push([a, b]);
        }
    }
    if start != end || boundary.is_empty() {
        return Err("Expected closed boundary loops".into());
    }
    Ok((n, boundary))
}
fn strip(m: &mut Mesh, [a, b]: Edge, [x, y]: [V; 2]) {
    let (p, q) = (m.points[a as usize], m.points[b as usize]);
    let i = vertex(m, a, p, Some([0., 0.]));
    vertex(m, b, q, Some([1., 0.]));
    vertex(m, b, y, Some([1., 1.]));
    vertex(m, a, x, Some([0., 1.]));
    m.faces.extend([[i, i + 1, i + 2], [i, i + 2, i + 3]]);
}
fn lift(m: &mut Mesh, s: &Selection, ids: &[u32], height: f64, width: f64) -> Result<()> {
    if height == 0. && width == 0. {
        return Err("Empty extrusion".into());
    }
    let (n, boundary) = rim(m, &s.faces, ids)?;
    let mut directions = HashMap::new();
    for &[a, b] in &boundary {
        let u = n
            .cross(m.points[b as usize] - m.points[a as usize])
            .normalize();
        for i in [a, b] {
            *directions.entry(ids[i as usize]).or_insert(V::ZERO) += u;
        }
    }
    let mut copies = HashMap::new();
    check_size(
        m.points.len() + s.vertices.len() + 4 * boundary.len(),
        m.faces.len() + 2 * boundary.len(),
    )?;
    for &i in &s.faces {
        let old = m.faces[i];
        let mut top = old;
        for v in &mut top {
            let a = *v;
            let bisector = directions.get(&ids[a as usize]).copied();
            let mut p = m.points[a as usize] + height * n;
            if let Some(d) = bisector {
                if d.length_squared() < 1e-10 {
                    return Err("Degenerate bevel corner".into());
                }
                p += d * (2. * width / d.length_squared());
            }
            *v = *copies.entry(a).or_insert_with(|| vertex(m, a, p, None));
        }
        if m.normal(top).dot(n) <= 0. {
            return Err("Inset crosses an interior vertex. Reduce width".into());
        }
        m.faces[i] = top;
    }
    for [a, b] in boundary {
        let (p, q) = (m.points[copies[&a] as usize], m.points[copies[&b] as usize]);
        if (q - p).dot(m.points[b as usize] - m.points[a as usize]) <= 0. {
            return Err("Bevel exceeds edge length".into());
        }
        strip(m, [a, b], [p, q]);
    }
    Ok(())
}

// Difference with a coaxial cylinder on a convex, straight extrusion.
// Reject stepped, concave, or multi-shell stock instead of guessing a cut.
fn bore(m: &mut Mesh, s: &Selection, ids: &[u32], center: V, r: f64, steps: usize) -> Result<()> {
    let (n, front) = rim(m, &s.faces, ids)?;
    let a = m.points[front[0][0] as usize];
    let bottom = m.points.iter().map(|p| (*p - a).dot(n)).fold(0., f64::min);
    if bottom >= -1e-7 {
        return Err("Missing opposite cap".into());
    }
    let low = |p: V| ((p - a).dot(n) - bottom).abs() < 1e-6;
    let back: BTreeSet<_> = m
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.iter().all(|&v| low(m.points[v as usize])))
        .map(|(i, _)| i)
        .collect();
    let (other, rear) = rim(m, &back, ids)?;
    let fail = || "Bore requires matching convex caps on straight stock".to_string();
    if n.dot(other) > -0.999999 || front.len() != rear.len() || front.len() > 4096 {
        return Err(fail());
    }
    let origin = center + n * (a - center).dot(n);
    let axis = n.any_orthonormal_vector();
    let up = n.cross(axis);
    let proj = |p: V| [(p - origin).dot(axis), (p - origin).dot(up)];
    let ring = |loop_edges: &[Edge]| -> Result<Vec<u32>> {
        let next: BTreeMap<_, _> = loop_edges
            .iter()
            .map(|&[a, b]| (ids[a as usize], (a, ids[b as usize])))
            .collect();
        let start = ids[loop_edges[0][0] as usize];
        let mut cur = start;
        let mut out = vec![];
        loop {
            let &(v, b) = next.get(&cur).ok_or_else(fail)?;
            out.push(v);
            cur = b;
            if cur == start {
                break;
            }
        }
        if out.len() != loop_edges.len() {
            return Err(fail());
        }
        Ok(out)
    };
    let rings = [ring(&front)?, ring(&rear)?];
    let allowed: HashSet<_> = rings.iter().flatten().map(|&i| ids[i as usize]).collect();
    let mut wall = BTreeMap::new();
    for (i, &f) in m.faces.iter().enumerate() {
        if back.contains(&i) || s.faces.contains(&i) {
            continue;
        }
        if f.iter().any(|&x| !allowed.contains(&ids[x as usize]))
            || m.normal(f).normalize_or_zero().dot(n).abs() > 1e-5
        {
            return Err(fail());
        }
        for [a, b] in sides(f) {
            *wall
                .entry(edge(ids[a as usize], ids[b as usize]))
                .or_insert(0usize) += 1;
        }
    }
    for &[a, b] in front.iter().chain(&rear) {
        if wall.get(&edge(ids[a as usize], ids[b as usize])) != Some(&1) {
            return Err(fail());
        }
    }
    for &[a, b] in &front {
        let p = m.points[a as usize];
        let inwards = n.cross(m.points[b as usize] - p).normalize();
        if (origin - p).dot(inwards) <= r + 1e-7 {
            return Err("Bore reaches outer wall".into());
        }
        if rings[0]
            .iter()
            .any(|&x| (m.points[x as usize] - p).dot(inwards) < -1e-7)
            || !rings[1]
                .iter()
                .any(|&x| m.points[x as usize].distance(p + n * bottom) < 1e-6)
        {
            return Err(fail());
        }
    }
    check_size(
        m.points.len() + steps * 6,
        m.faces.len() + front.len() * 2 + steps * 4,
    )?;
    let mut caps = Vec::new();
    let mut holes = [vec![], vec![]];
    for (k, set) in rings.into_iter().enumerate() {
        let mut v = set;
        let start = v.len();
        let mut coords: Vec<_> = v.iter().flat_map(|&i| proj(m.points[i as usize])).collect();
        for j in 0..steps {
            let (sn, cs) = (std::f64::consts::TAU * j as f64 / steps as f64).sin_cos();
            let p = origin + n * (bottom * k as f64) + r * (axis * cs + up * sn);
            let mut sample = None;
            for &i in if k == 0 { &s.faces } else { &back } {
                let f = m.faces[i];
                let [a, b, c] = f.map(|i| m.points[i as usize]);
                let normal = m.normal(f);
                let weights = [
                    (b - p).cross(c - p),
                    (c - p).cross(a - p),
                    (a - p).cross(b - p),
                ]
                .map(|x| x.dot(normal) / normal.length_squared());
                if weights.iter().all(|&w| w >= -1e-6) {
                    sample = Some((f, weights));
                    break;
                }
            }
            let (face, weights) = sample.ok_or("Bore outside the selected cap")?;
            let id = vertex(m, face[0], p, None);
            for (name, a) in &mut m.attrs {
                if name == "_TULIGO_PART" {
                    continue;
                }
                for d in 0..a.dim {
                    let val = (0..3)
                        .map(|i| a.at(face[i])[d] as f64 * weights[i])
                        .sum::<f64>();
                    a.data[id as usize * a.dim + d] = val as f32;
                }
            }
            v.push(id);
            holes[k].push(id);
            coords.extend(proj(p));
        }
        let tri = earcutr::earcut(&coords, &[start], 2).map_err(error)?;
        for f in tri.chunks_exact(3) {
            let mut face = [v[f[0]], v[f[1]], v[f[2]]];
            if (m.normal(face).dot(n) < 0.) != (k == 1) {
                face.swap(0, 1);
            }
            caps.push(face);
        }
    }
    let mut i = 0;
    m.faces.retain(|_| {
        let keep = !s.faces.contains(&i) && !back.contains(&i);
        i += 1;
        keep
    });
    m.faces.extend(caps);
    for j in 0..steps {
        let k = (j + 1) % steps;
        let [a, b] = [holes[0][j], holes[0][k]];
        strip(
            m,
            [a, b],
            [
                m.points[holes[1][j] as usize],
                m.points[holes[1][k] as usize],
            ],
        );
    }
    Ok(())
}

fn shading(m: &mut Mesh, src: &Mesh, rigid_copies: bool) -> Result<()> {
    let mut normals = vec![V::ZERO; m.points.len()];
    let mut changed = vec![false; m.points.len()];
    for (i, &f) in m.faces.iter().enumerate() {
        let n = m.normal(f);
        let old = src.faces.get(i);
        let altered = old != Some(&f)
            || f.iter()
                .any(|&j| src.points.get(j as usize) != Some(&m.points[j as usize]));
        if altered {
            let [a, b, c] = f.map(|j| m.points[j as usize].as_vec3().as_dvec3());
            if n.length_squared() < 1e-28 || (b - a).cross(c - a).length_squared() < 1e-28 {
                return Err(format!("Degenerate output face {i} at GLB precision"));
            }
        }
        if rigid_copies {
            continue;
        }
        for v in f {
            normals[v as usize] += n;
            changed[v as usize] |= altered;
        }
    }
    if rigid_copies {
        return Ok(());
    }
    for (i, &f) in src.faces.iter().enumerate() {
        if m.faces.get(i) != Some(&f) {
            for v in f {
                changed[v as usize] = true
            }
        }
    }
    for (i, n) in normals.into_iter().enumerate() {
        if !changed[i] {
            continue;
        }
        let Some(n) = n.try_normalize() else { continue };
        if let Some(ch) = m.attrs.get_mut("NORMAL") {
            ch.data[i * 3..i * 3 + 3].copy_from_slice(&n.as_vec3().to_array());
        }
        if let Some(ch) = m.attrs.get_mut("TANGENT") {
            let v = &mut ch.data[i * 4..i * 4 + 4];
            let t = V::new(v[0] as f64, v[1] as f64, v[2] as f64);
            let t = (t - n * n.dot(t))
                .try_normalize()
                .unwrap_or_else(|| n.any_orthonormal_vector());
            v[..3].copy_from_slice(&t.as_vec3().to_array());
            v[3] = if v[3] < 0. { -1. } else { 1. };
        }
    }
    Ok(())
}

// Use position IDs only for the seam-aware audit, never as attribute indices.
pub(super) fn audit(m: &Mesh, ids: &[u32]) -> Result<Value> {
    let mut edges = HashMap::<Edge, (usize, i32)>::with_capacity(m.faces.len() * 2);
    for &face in &m.faces {
        for [a, b] in sides(face.map(|i| ids[i as usize])) {
            if a == b {
                return Err("Collapsed edge at GLB precision".into());
            }
            let c = edges.entry(edge(a, b)).or_default();
            c.0 += 1;
            c.1 += if a < b { 1 } else { -1 };
        }
    }
    let mut open = 0;
    let mut invalid = 0;
    for &(count, d) in edges.values() {
        if count == 1 {
            open += 1
        } else if count != 2 || d != 0 {
            invalid += 1
        }
    }
    Ok(json!({"boundary":open,"inconsistent_or_nonmanifold":invalid,"edges":edges.len()}))
}

fn array(m: &mut Mesh, count: usize, axis: V, step: f64, pivot: V, delta: V) -> Result<()> {
    let (v, f) = (m.points.len(), m.faces.len());
    check_size(v * count, f * count)?;
    for k in 1..count {
        let rot = glam::DQuat::from_axis_angle(axis, k as f64 * step);
        for i in 0..v {
            let p = pivot + rot * (m.points[i] - pivot) + delta * k as f64;
            let idx = vertex(m, i as u32, p, None) as usize;
            for name in ["NORMAL", "TANGENT"] {
                if let Some(attr) = m.attrs.get_mut(name) {
                    let start = idx * attr.dim;
                    let xyz = &mut attr.data[start..start + 3];
                    let v = glam::Vec3::from_slice(xyz).as_dvec3();
                    xyz.copy_from_slice(&(rot * v).as_vec3().to_array());
                }
            }
        }
        for i in 0..f {
            m.faces.push(m.faces[i].map(|j| j + (v * k) as u32));
        }
    }
    Ok(())
}
pub(super) fn eval(src: &Mesh, spec: &Value, other: Option<&Mesh>) -> Result<Mesh> {
    let op = spec["op"].as_str().ok_or("Expected op")?;
    let args: &[&str] = match op {
        "move" => &["delta_m"],
        "scale" => &["factor", "pivot_m"],
        "brush" => &["center_m", "delta_m", "radius_m"],
        "subdivide" | "delete" => &[],
        "extrude" => &["height_m"],
        "bevel" => &["width_m", "height_m"],
        "bore" => &["center_m", "radius_m", "segments"],
        "mix" => &["other", "weight"],
        "array" => &["count", "pivot_m", "angle_deg", "delta_m"],
        "inflate" => &["distance_m"],
        "smooth" => &["weight"],
        _ => return Err(format!("Unknown edit operation {op}")),
    };
    let mut keys = vec!["id", "primitive", "op", "input"];
    if op != "array" {
        keys.push("select")
    }
    keys.extend_from_slice(args);
    fields_only(spec, &keys)?;
    let ids = weld(src);
    let all = json!({"all":true});
    let sel = Selection::read(src, spec.get("select").unwrap_or(&all), &ids)?;
    let mut m = src.clone();
    let point = |key: &str| vec3(&spec[key]).map_err(|e| format!("{key}: {e}"));
    let pivot = || spec.get("pivot_m").map_or(Ok(V::ZERO), vec3);
    let mut topology = false;
    match op {
        "move" | "brush" => {
            let delta = point("delta_m")?;
            let brush = if op == "brush" {
                Some((point("center_m")?, num(spec, "radius_m", 1e-8, 1e5)?))
            } else {
                None
            };
            let mut moved = false;
            for &i in &sel.vertices {
                let p = &mut m.points[i as usize];
                let weight = if let Some((o, r)) = brush {
                    let x = (1. - p.distance(o) / r).clamp(0., 1.);
                    x * x * (3. - 2. * x)
                } else {
                    1.
                };
                *p += delta * weight;
                moved |= weight > 0.;
            }
            if !moved {
                return Err("Brush missed the selection".into());
            }
        }
        "scale" => {
            let f = point("factor")?.abs();
            if f.min_element() < 1e-6
                || spec["factor"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v.as_f64().unwrap() <= 0.)
            {
                return Err("Scale must be positive".into());
            }
            let o = pivot()?;
            for &i in &sel.vertices {
                let p = &mut m.points[i as usize];
                *p = o + (*p - o) * f
            }
        }
        "smooth" | "inflate" => {
            let mut sums = vec![V::ZERO; m.points.len()];
            let mut count = vec![0.; m.points.len()];
            for &f in &m.faces {
                let n = m.normal(f);
                for [a, b] in sides(f) {
                    let (i, j) = (ids[a as usize] as usize, ids[b as usize] as usize);
                    if op == "smooth" {
                        sums[i] += m.points[j];
                        sums[j] += m.points[i];
                        count[i] += 1.;
                        count[j] += 1.;
                    } else {
                        sums[i] += n
                    }
                }
            }
            let amount = if op == "smooth" {
                num(spec, "weight", 0., 1.)?
            } else {
                num(spec, "distance_m", -1e4, 1e4)?
            };
            for &i in &sel.vertices {
                let id = ids[i as usize] as usize;
                let p = &mut m.points[i as usize];
                if op == "smooth" {
                    *p = p.lerp(sums[id] / count[id], amount)
                } else {
                    *p += sums[id].normalize_or_zero() * amount
                }
            }
        }
        "mix" => {
            let b = other.ok_or("Mix needs a second input")?;
            if src.faces != b.faces || src.points.len() != b.points.len() {
                return Err("Mix requires identical topology".into());
            }
            let t = num(spec, "weight", 0., 1.)?;
            for &i in &sel.vertices {
                let v = i as usize;
                m.points[v] = m.points[v].lerp(b.points[v], t);
            }
        }
        "array" => {
            let count = integer(spec, "count", 2, 1024)?;
            let delta = spec.get("delta_m").map_or(Ok(V::ZERO), vec3)?;
            let step = optional(spec, "angle_deg", 0., -360., 360.)?.to_radians();
            if delta == V::ZERO && step == 0. {
                return Err("Array needs an offset or rotation".into());
            }
            array(&mut m, count, V::Y, step, pivot()?, delta)?;
        }
        "delete" => {
            if sel.faces.is_empty() || sel.faces.len() == m.faces.len() {
                return Err("Delete needs a proper subset of faces".into());
            }
            let mut i = 0;
            m.faces.retain(|_| {
                i += 1;
                !sel.faces.contains(&(i - 1))
            });
        }
        "subdivide" => {
            topology = true;
            split(&mut m, &sel, &ids)?;
        }
        "extrude" | "bevel" => {
            topology = true;
            let w = if op == "bevel" {
                num(spec, "width_m", 1e-8, 1e4)?
            } else {
                0.
            };
            let h = if op == "bevel" {
                optional(spec, "height_m", w, -1e4, 1e4)?
            } else {
                num(spec, "height_m", -1e4, 1e4)?
            };
            lift(&mut m, &sel, &ids, h, w)?;
        }
        "bore" => {
            topology = true;
            bore(
                &mut m,
                &sel,
                &ids,
                point("center_m")?,
                num(spec, "radius_m", 1e-8, 1e4)?,
                integer(spec, "segments", 6, 256)?,
            )?;
        }
        _ => unreachable!(),
    }
    if m.points
        .iter()
        .any(|p| !p.is_finite() || p.abs().max_element() > 1e8)
    {
        return Err("Coordinates out of range".into());
    }
    shading(&mut m, src, op == "array")?;
    if topology {
        let prev = audit(src, &ids)?;
        let next = audit(&m, &weld(&m))?;
        if next["inconsistent_or_nonmanifold"] != 0
            || (prev["boundary"] == 0 && next["boundary"] != 0)
        {
            return Err("Edit opened a closed mesh or produced inconsistent topology".into());
        }
    }
    Ok(m)
}
