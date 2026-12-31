//! Verify real surface contact (including coplanar triangles) and blend only
//! neighbouring normals. Neither containment nor overlapping AABBs suffice.
use super::*;
use shapes::Mesh;

pub(super) type Pair<'a> = (&'a str, &'a str);
fn pair(v: &Value) -> Result<Pair<'_>> {
    let p = list(v, 2)?;
    if p.len() != 2 || p[0] == p[1] {
        return Err("expected two distinct contact names".into());
    }
    Ok((
        p[0].as_str().ok_or("contact name")?,
        p[1].as_str().ok_or("contact name")?,
    ))
}
pub(super) fn links(doc: &Value) -> Result<Vec<Pair<'_>>> {
    let mut pairs = Vec::new();
    for part in list(&doc["parts"], 1)? {
        if let Some(a) = part.get("attach") {
            pairs.push((string(part, "name")?, string(a, "parent")?));
        }
    }
    if let Some(items) = doc.get("contacts") {
        for item in list(items, 0)? {
            pairs.push(pair(item)?);
        }
    }
    if let Some(items) = doc.get("soft_joins") {
        for item in list(items, 0)? {
            pairs.push(pair(&item["parts"])?);
        }
    }
    let mut seen = HashSet::new();
    pairs.retain(|&(a, b)| seen.insert((a.min(b), a.max(b))));
    Ok(pairs)
}

const EPS: f64 = 1e-8;
type Tri = [V; 3];
pub(super) fn intersects(a: Tri, b: Tri) -> bool {
    let edges = |[p, q, r]: Tri| [q - p, r - q, p - r];
    let (e, f) = (edges(a), edges(b));
    let (n, m) = (e[0].cross(e[1]), f[0].cross(f[1]));
    let overlap = |axis: V| {
        let range = |points: Tri| {
            let p = V::from_array(points.map(|p| (p - a[0]).dot(axis)));
            (p.min_element(), p.max_element())
        };
        let ((lo, hi), (l, h)) = (range(a), range(b));
        let margin = axis.length() * EPS;
        lo <= h + margin && l <= hi + margin
    };
    overlap(n)
        && overlap(m)
        && e.iter().all(|u| overlap(u.cross(n)))
        && f.iter().all(|v| overlap(v.cross(m)))
        && e.iter().all(|u| f.iter().all(|v| overlap(u.cross(*v))))
}

struct Face {
    p: Tri,
    bounds: Bounds,
}
fn overlap(a: Bounds, b: Bounds) -> bool {
    a.lo.cmple(b.hi + EPS).all() && b.lo.cmple(a.hi + EPS).all()
}
fn bounds(mesh: &Mesh) -> Bounds {
    let mut b = Bounds::new();
    for &p in &mesh.points {
        b.extend(p);
    }
    b
}
fn faces(mesh: &Mesh, clip: Bounds) -> Vec<Face> {
    mesh.indices
        .chunks_exact(3)
        .filter_map(|f| {
            let p = [f[0], f[1], f[2]].map(|k| mesh.points[k as usize]);
            let mut bounds = Bounds::new();
            for x in p {
                bounds.extend(x);
            }
            overlap(bounds, clip).then_some(Face { p, bounds })
        })
        .collect()
}

// Recursively split the larger candidate set along the widest overlapping axis.
fn touches(a: &mut [Face], b: &mut [Face]) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if b.len() > a.len() {
        return touches(b, a);
    }
    if a.len() <= 12 {
        return a.iter().any(|x| {
            b.iter()
                .any(|y| overlap(x.bounds, y.bounds) && intersects(x.p, y.p))
        });
    }
    let extent = |set: &[Face]| {
        let mut bounds = Bounds::new();
        for f in set {
            bounds.extend(f.bounds.lo);
            bounds.extend(f.bounds.hi);
        }
        bounds
    };
    let left = extent(a);
    if !overlap(left, extent(b)) {
        return false;
    }
    let size = left.hi - left.lo;
    let axis = if size.x == size.max_element() {
        0
    } else if size.y > size.z {
        1
    } else {
        2
    };
    let half = a.len() / 2;
    a.select_nth_unstable_by(half, |x, y| {
        x.bounds.center()[axis].total_cmp(&y.bounds.center()[axis])
    });
    let (lo, hi) = a.split_at_mut(half);
    touches(lo, b) || touches(hi, b)
}

pub(super) fn verify(a: &Mesh, b: &Mesh, names: Pair<'_>) -> Result<()> {
    let x = bounds(a);
    let y = bounds(b);
    if !overlap(x, y) || !touches(&mut faces(a, y), &mut faces(b, x)) {
        return Err(format!("Detached surfaces: {} and {}", names.0, names.1));
    }
    Ok(())
}

#[derive(Default, Clone, Copy)]
struct Accumulator {
    normal: V,
    weight: f64,
    max: f64,
}
impl Accumulator {
    fn add(&mut self, n: V, w: f64) {
        self.normal += n * w;
        self.weight += w;
        self.max = self.max.max(w);
    }
}

pub(super) fn smooth<'a>(
    doc: &'a Value,
    meshes: &HashMap<&'a str, Mesh>,
    fused: &[&str],
) -> Result<HashMap<&'a str, Vec<V>>> {
    let Some(joins) = doc.get("soft_joins") else {
        return Ok(HashMap::new());
    };
    let mut normals = HashMap::new();
    let mut changes = HashMap::new();
    for join in list(joins, 0)? {
        fields(join, &["parts", "radius_m"])?;
        let (a, b) = pair(&join["parts"])?;
        let r = positive(join, "radius_m").map_err(|_| "invalid soft join radius")?;
        for name in [a, b] {
            if fused.contains(&name) {
                return Err("remove soft_joins on fused parts".into());
            }
            let mesh = meshes
                .get(name)
                .ok_or("soft join requires organic surfaces")?;
            if !normals.contains_key(name) {
                normals.insert(name, mesh.normals()?);
                changes.insert(name, vec![Accumulator::default(); mesh.points.len()]);
            }
        }
        let (x, y) = (&meshes[a].points, &meshes[b].points);
        let (nx, ny) = (&normals[a], &normals[b]);
        let mut ax = changes.remove(a).ok_or("missing join surface")?;
        let ay = changes.get_mut(b).ok_or("missing join surface")?;
        let mut cells: HashMap<glam::I64Vec3, Vec<usize>> = HashMap::new();
        let cell = |v: V| (v / r).floor().as_i64vec3();
        for (i, &v) in y.iter().enumerate() {
            cells.entry(cell(v)).or_default().push(i);
        }
        for (i, &u) in x.iter().enumerate() {
            let q = cell(u);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(bucket) = cells.get(&glam::I64Vec3::new(
                            q.x.saturating_add(dx),
                            q.y.saturating_add(dy),
                            q.z.saturating_add(dz),
                        )) else {
                            continue;
                        };
                        for &j in bucket {
                            let d = u.distance_squared(y[j]) / (r * r);
                            if d >= 1. {
                                continue;
                            }
                            let w = (1. - d).powi(3) * (1. + 2. * nx[i].dot(ny[j])).clamp(0., 1.);
                            ax[i].add(ny[j], w);
                            ay[j].add(nx[i], w);
                        }
                    }
                }
            }
        }
        changes.insert(a, ax);
    }
    for (name, ns) in &mut normals {
        for (normal, delta) in ns.iter_mut().zip(&changes[name]) {
            *normal = (*normal + delta.normal * (delta.max / delta.weight.max(1e-12)))
                .normalize_or(*normal);
        }
    }
    Ok(normals)
}
