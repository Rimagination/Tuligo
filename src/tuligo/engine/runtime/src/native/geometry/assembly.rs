//! Optional advisory audit of the exported, world-space surfaces.
//! Graph connectivity is geometric, not a test of structural stability.
use super::*;
type Tri = [V; 3];
const EPS: f64 = 1e-8;

fn separation(a: Bounds, b: Bounds) -> f64 {
    (a.lo - b.hi).max(b.lo - a.hi).max(V::ZERO).length_squared()
}

struct Tree {
    bounds: Bounds,
    branches: Option<Box<[Tree; 2]>>,
    range: std::ops::Range<usize>,
}
impl Tree {
    fn build(tris: &mut [Tri], start: usize) -> Self {
        let mut bounds = Bounds::new();
        for &p in tris.iter().flatten() {
            bounds.extend(p);
        }
        let range = start..start + tris.len();
        let branches = if tris.len() > 8 {
            let span = bounds.hi - bounds.lo;
            let axis = if span.x == span.max_element() {
                0
            } else if span.y > span.z {
                1
            } else {
                2
            };
            let mid = tris.len() / 2;
            let key = |t: &Tri| t[0][axis] + t[1][axis] + t[2][axis];
            tris.select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let (a, b) = tris.split_at_mut(mid);
            Some(Box::new([
                Self::build(a, start),
                Self::build(b, start + mid),
            ]))
        } else {
            None
        };
        Self {
            bounds,
            branches,
            range,
        }
    }
}
fn edges([a, b, c]: Tri) -> [(V, V); 3] {
    [(a, b), (b, c), (c, a)]
}
fn normal([a, b, c]: Tri) -> V {
    (b - a).cross(c - a)
}
fn straddles(t: Tri, plane: Tri) -> bool {
    let n = normal(plane).normalize();
    let d = V::from_array(t.map(|p| (p - plane[0]).dot(n)));
    d.min_element() < -EPS && d.max_element() > EPS
}
fn point_segment(p: V, a: V, b: V) -> f64 {
    let v = b - a;
    let t = ((p - a).dot(v) / v.length_squared()).clamp(0., 1.);
    (p - a - v * t).length_squared()
}
// Disjoint triangles attain their minimum at a vertex/face or edge/edge pair.
fn distance2(a: Tri, b: Tri) -> f64 {
    let mut d = f64::INFINITY;
    for (source, target) in [(a, b), (b, a)] {
        let n = normal(target);
        for p in source {
            if edges(target)
                .iter()
                .all(|&(x, y)| (y - x).cross(p - x).dot(n) >= 0.)
            {
                d = d.min((p - target[0]).dot(n).powi(2) / n.length_squared());
            } else {
                for (x, y) in edges(target) {
                    d = d.min(point_segment(p, x, y));
                }
            }
        }
    }
    for (p, q) in edges(a) {
        for (r, s) in edges(b) {
            let (u, v, w) = (q - p, s - r, r - p);
            let n = u.cross(v);
            let den = n.length_squared();
            if den == 0. {
                continue;
            }
            let x = w.cross(v).dot(n);
            let y = w.cross(u).dot(n);
            if (0.0..=den).contains(&x) && (0.0..=den).contains(&y) {
                d = d.min(w.dot(n).powi(2) / den);
            }
        }
    }
    d
}

struct Query<'a> {
    best: f64,
    crossing: bool,
    may_cross: bool,
    budget: &'a mut usize,
}
impl Query<'_> {
    fn visit(&mut self, a: &Tree, x: &[Tri], b: &Tree, y: &[Tri]) -> Result<()> {
        if self.crossing
            || (self.best == 0. && !self.may_cross)
            || separation(a.bounds, b.bounds) > self.best.max(EPS * EPS)
        {
            return Ok(());
        }
        if a.range.len() < b.range.len() {
            return self.visit(b, y, a, x);
        }
        if let Some(parts) = &a.branches {
            let first = usize::from(
                separation(parts[1].bounds, b.bounds) < separation(parts[0].bounds, b.bounds),
            );
            self.visit(&parts[first], x, b, y)?;
            return self.visit(&parts[1 - first], x, b, y);
        }
        for &p in &x[a.range.clone()] {
            for &q in &y[b.range.clone()] {
                *self.budget = self
                    .budget
                    .checked_sub(1)
                    .ok_or("Assembly too dense, split into smaller groups")?;
                if joins::intersects(p, q) {
                    self.best = 0.;
                    self.crossing = straddles(p, q) && straddles(q, p);
                    if self.crossing || !self.may_cross {
                        return Ok(());
                    }
                } else if self.best > 0. {
                    self.best = self.best.min(distance2(p, q));
                }
            }
        }
        Ok(())
    }
}
pub(super) fn report(
    scene: &read::Scene,
    mut surfaces: Vec<Vec<Tri>>,
    cfg: &Value,
) -> Result<Value> {
    fields(cfg, &["ground_m", "tolerance_m", "search_m"])?;
    let ground = scalar(cfg, "ground_m", 0.)?;
    let tol = scalar(cfg, "tolerance_m", 0.0001)?;
    let search = scalar(cfg, "search_m", 0.01)?;
    if !(EPS..=1.).contains(&tol) || !(tol..=1.).contains(&search) {
        return Err("Expected 1e-8 <= tolerance_m <= search_m <= 1".into());
    }
    let nodes = &scene.nodes;
    let count = nodes.len();
    let mut graph = vec![Vec::new(); count];
    let mut roots: Vec<Option<Tree>> = (0..count).map(|_| None).collect();
    let mut pairs = Vec::new();
    let mut crossing = 0;
    let mut skipped = 0;
    let mut budget = 12_000_000usize;
    let mut candidates = Vec::new();
    let mut nearby = vec![Bounds::new(); count];
    let mut order: Vec<_> = (0..count).collect();
    order.sort_by(|&i, &j| nodes[i].bounds.lo.x.total_cmp(&nodes[j].bounds.lo.x));
    for (k, &i) in order.iter().enumerate() {
        let a = nodes[i].bounds;
        for &j in &order[k + 1..] {
            let b = nodes[j].bounds;
            if b.lo.x > a.hi.x + search {
                break;
            }
            if separation(a, b) > search * search {
                continue;
            }
            candidates.push((i, j));
            if candidates.len() > 50_000 {
                return Err("Too many nearby parts for assembly inspection".into());
            }
            for (id, other) in [(i, b), (j, a)] {
                nearby[id].extend(other.lo);
                nearby[id].extend(other.hi);
            }
        }
    }
    // A face outside every neighbour's expanded bounds cannot contribute.
    // Clip once before partitioning, especially for small fittings on dense meshes.
    for (id, t) in surfaces.iter_mut().enumerate() {
        let cover = nearby[id];
        let mut valid = 0;
        t.retain(|&tri| {
            if normal(tri).length_squared() == 0. {
                skipped += 1;
                return false;
            }
            valid += 1;
            let mut bounds = Bounds::new();
            for p in tri {
                bounds.extend(p);
            }
            cover.lo.x.is_finite() && separation(bounds, cover) <= search * search
        });
        if valid == 0 {
            return Err(format!("No valid faces in {}", nodes[id].name));
        }
        if !t.is_empty() {
            roots[id] = Some(Tree::build(t, 0));
        }
    }
    for &(i, j) in &candidates {
        let (Some(left), Some(right)) = (&roots[i], &roots[j]) else {
            continue;
        };
        let (a, b) = (nodes[i].bounds, nodes[j].bounds);
        let overlap = a.hi.min(b.hi) - a.lo.max(b.lo);
        let mut query = Query {
            best: search * search + f64::EPSILON,
            crossing: false,
            may_cross: overlap.min_element() > EPS,
            budget: &mut budget,
        };
        query.visit(left, &surfaces[i], right, &surfaces[j])?;
        if query.best > search * search {
            continue;
        }
        let distance = query.best.sqrt();
        if distance <= tol {
            graph[i].push(j);
            graph[j].push(i);
        }
        let relation = if query.crossing {
            crossing += 1;
            "crossing"
        } else if distance <= tol {
            "touching"
        } else {
            "near"
        };
        pairs.push(
            json!({"a":nodes[i].name,"b":nodes[j].name,"relation":relation,"gap_m":distance}),
        );
    }
    let mut seen = vec![false; count];
    let mut unsupported = Vec::new();
    let mut below = Vec::new();
    for i in 0..count {
        if nodes[i].bounds.lo.z < ground - tol {
            below.push(&nodes[i].name);
        }
        if seen[i] {
            continue;
        }
        let mut stack = vec![i];
        let mut group = Vec::new();
        let mut grounded = false;
        seen[i] = true;
        while let Some(v) = stack.pop() {
            group.push(&nodes[v].name);
            grounded |= (nodes[v].bounds.lo.z - ground).abs() <= tol;
            for &u in &graph[v] {
                if !seen[u] {
                    stack.push(u);
                    seen[u] = true;
                }
            }
        }
        if !grounded {
            unsupported.push(group);
        }
    }
    Ok(
        json!({"ground_m":ground,"tolerance_m":tol,"search_m":search,"pairs":pairs,
        "crossing_pairs":crossing,"ungrounded_components":unsupported,"below_ground":below,
        "candidate_pairs":candidates.len(),"triangle_tests":12_000_000-budget,"skipped_degenerate":skipped,
        "review_required":crossing>0||!unsupported.is_empty()||!below.is_empty()||skipped>0}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separated_skew_edges() {
        let a = [V::ZERO, V::X, V::new(0.5, -1., 0.)];
        let b = [
            V::new(0.5, 0., 1.),
            V::new(0.5, 0., -1.),
            V::new(0.5, 1., 0.),
        ]
        .map(|v| v + V::Y * 0.006);
        assert!((distance2(a, b).sqrt() - 0.006).abs() < 1e-10);
    }
    #[test]
    fn gaps_and_crossings_are_distinct() {
        let mut model = json!({"metres_per_unit":1,"parts":[
          {"kind":"cylinder","material":"Bronze","name":"base","params":{"radius":0.4,"height":0.2,"segments":24}},
          {"kind":"cylinder","material":"Bronze","name":"top","origin":[0,0,0.2],"params":{"radius":0.2,"height":0.3,"segments":16}}]});
        let audit = |m: &Value| {
            let glb = super::super::model(m).unwrap();
            inspect(
                &glb,
                Some(&json!({"metres_per_unit":1,"rules":[],"assembly":{}})),
            )
            .unwrap()
        };
        let r = audit(&model);
        assert_eq!(r["review_required"], false);
        model["parts"][1]["origin"][2] = json!(0.205);
        let r = audit(&model);
        assert_eq!(r["review_required"], true);
        assert_eq!(r["assembly"]["pairs"][0]["relation"], "near");
        assert_eq!(r["assembly"]["ungrounded_components"], json!([["top"]]));
        model["parts"][1]["origin"][2] = json!(0.195);
        assert_eq!(audit(&model)["assembly"]["crossing_pairs"], 1);
    }
}
