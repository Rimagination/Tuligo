//! Closed, indexed shells. Parent coordinates are sampled on the emitted
//! triangulation. A pole has one vertex even when sampled from many turns.
use super::*;
use glam::DMat3;
use shapes::Mesh;
use std::f64::consts::{PI, TAU};

#[cfg(test)]
#[path = "organic_tests.rs"]
mod tests;

pub(super) fn is_skin(kind: &str) -> bool {
    matches!(kind, "organic" | "oval" | "patch" | "mirror")
}

fn unit(v: V) -> Result<V> {
    if v.length() < 1e-10 {
        return Err("singular skin axis, tangent or width".into());
    }
    v.try_normalize()
        .ok_or_else(|| "singular skin frame".into())
}

struct Skin {
    n: usize,
    grid: Vec<V>,
}
impl Skin {
    fn rows(&self) -> usize {
        self.grid.len() / self.n
    }
    fn at(&self, i: usize, j: usize) -> V {
        self.grid[i * self.n + j % self.n]
    }

    fn mesh(&self) -> Result<Mesh> {
        let mut m = Mesh::default();
        let mut prev = Vec::new();
        for i in 0..self.rows() {
            let row = &self.grid[i * self.n..(i + 1) * self.n];
            let start = m.points.len() as u32;
            let pole = row.iter().all(|x| *x == row[0]);
            let ids = if pole {
                m.points.push(row[0]);
                vec![start; self.n]
            } else {
                m.points.extend(row);
                (start..start + self.n as u32).collect()
            };
            if i > 0 {
                for j in 0..self.n {
                    let k = (j + 1) % self.n;
                    let [a, b, c, d] = [prev[j], prev[k], ids[k], ids[j]];
                    if a != b {
                        m.indices.extend([a, b, d]);
                    }
                    if c != d {
                        m.indices.extend([b, c, d]);
                    }
                }
            }
            if !pole && (i == 0 || i + 1 == self.rows()) {
                let center = m.points.len() as u32;
                m.points
                    .push(row.iter().copied().sum::<V>() / self.n as f64);
                for j in 0..self.n {
                    let (a, b) = (ids[j], ids[(j + 1) % self.n]);
                    m.indices.extend(if i == 0 {
                        [center, b, a]
                    } else {
                        [center, a, b]
                    });
                }
            }
            prev = ids;
        }
        // Test the serialized precision, including very thin patches and distant objects.
        for p in &mut m.points {
            *p = p.as_vec3().as_dvec3();
            if !p.is_finite() {
                return Err("nonfinite skin vertex".into());
            }
        }
        for f in m.indices.chunks_exact(3) {
            let [a, b, c] = [f[0], f[1], f[2]].map(|k| m.points[k as usize]);
            if (b - a).cross(c - a) == V::ZERO {
                return Err("skin collapsed at GLB precision".into());
            }
        }
        if m.indices.is_empty() {
            return Err("skin needs nonzero interior radii".into());
        }
        Ok(m)
    }

    fn sample(&self, uv: [f64; 2]) -> Result<(V, DMat3)> {
        let [u, v] = uv;
        if !u.is_finite() || !(0. < v && v < 1.) {
            return Err("expected a finite turn and 0 < v < 1 away from poles".into());
        }
        let last = self.rows() - 1;
        let x = u.rem_euclid(1.) * self.n as f64;
        let y = v * last as f64;
        let (j, i) = (x.floor() as usize, (y.floor() as usize).min(last - 1));
        let (s, t) = (x.fract(), y - i as f64);
        let (a, b, c, d) = (
            self.at(i, j),
            self.at(i, j + 1),
            self.at(i + 1, j + 1),
            self.at(i + 1, j),
        );
        let p = a + s * (b - a) + t * (d - a) + (s + t - 1.).max(0.) * (a + c - b - d);
        let tangent = |row: usize, col: usize| {
            let du = self.at(row, col + 1) - self.at(row, col + self.n - 1);
            let dv = self.at((row + 1).min(last), col) - self.at(row.saturating_sub(1), col);
            [du, dv]
        };
        let axis = |k: usize| {
            let mix = |r| tangent(r, j)[k].lerp(tangent(r, j + 1)[k], s);
            mix(i).lerp(mix(i + 1), t)
        };
        let right = unit(axis(0))?;
        let normal = unit(right.cross(axis(1)))?;
        Ok((p, DMat3::from_cols(right, normal.cross(right), normal)))
    }
}

type Section = [f64; 5];
fn validate(rows: &[Section]) -> Result<()> {
    for (i, row) in rows.iter().enumerate() {
        let (x, y) = (row[3], row[4]);
        if x < 0.
            || y < 0.
            || (x == 0.) != (y == 0.)
            || (x == 0. && i > 0 && i + 1 < rows.len())
            || row.iter().any(|v| !v.is_finite())
        {
            return Err("expected positive interior radii and paired zero radii at poles".into());
        }
    }
    Ok(())
}

fn levels(p: &Value, steps: usize) -> Result<Vec<Section>> {
    let controls: Vec<Section> = list(&p["sections"], 2)?
        .iter()
        .map(array)
        .collect::<Result<_>>()?;
    validate(&controls)?;
    let end = (controls.len() - 1) * steps;
    match p.get("profile").map(Value::as_str) {
        None | Some(Some("interpolate")) => {
            let rows: Vec<_> = (0..=end)
                .map(|i| shapes::spline(&controls, steps, i))
                .collect();
            validate(&rows)?;
            Ok(rows)
        }
        Some(Some("bspline")) => {
            if controls.len() < 3 {
                return Err("bspline needs at least three control sections".into());
            }
            let mut padded = vec![[0.; 5]; controls.len() + 2];
            padded[1..=controls.len()].copy_from_slice(&controls);
            // Even spine continuation at a pole and odd radial continuation close the tip smoothly.
            let n = controls.len();
            for (i, j, k) in [(1, 2, 0), (n, n - 1, n + 1)] {
                let (p, q) = (padded[i], padded[j]);
                padded[k] = std::array::from_fn(|a| 2. * p[a] - q[a]);
                if p[3] == 0. {
                    for a in 0..3 {
                        padded[i][a] = (3. * p[a] - q[a]) * 0.5;
                        padded[k][a] = q[a];
                    }
                }
            }
            let mut rows = Vec::with_capacity(end + 1);
            rows.push(controls[0]);
            for k in 1..end {
                let t = (k % steps) as f64 / steps as f64;
                let s = k / steps;
                let w = [
                    (1. - t).powi(3),
                    4. - 6. * t * t + 3. * t.powi(3),
                    1. + 3. * t + 3. * t * t - 3. * t.powi(3),
                    t.powi(3),
                ];
                rows.push(std::array::from_fn(|a| {
                    (0..4).map(|j| w[j] * padded[s + j][a]).sum::<f64>() / 6.
                }));
            }
            rows.push(controls[n - 1]);
            validate(&rows)?;
            Ok(rows)
        }
        _ => Err("expected profile interpolate or bspline".into()),
    }
}

fn rings(p: &Value, n: usize, steps: usize) -> Result<Vec<V>> {
    let rows = levels(p, steps)?;
    let path = p["axis"] == "path";
    let smooth = p["profile"] == "bspline";
    let fixed = if path {
        V::ZERO
    } else {
        unit(vector(p, "axis", V::Z)?)?
    };
    let mut right = unit(vector(p, "width", V::X)?)?;
    let mut grid = Vec::with_capacity(rows.len() * n);
    let last = rows.len() - 1;
    let spine = |i: usize| V::new(rows[i][0], rows[i][1], rows[i][2]);
    for (i, section) in rows.iter().enumerate() {
        let axis = if path {
            let prev = if smooth && i < steps {
                2. * spine(0) - spine(steps - i)
            } else {
                spine(i.saturating_sub(steps))
            };
            let next = if smooth && i + steps > last {
                2. * spine(last) - spine(2 * last - i - steps)
            } else {
                spine((i + steps).min(last))
            };
            unit(next - prev)?
        } else {
            if i > 0 && (spine(i) - spine(i - 1)).dot(fixed) <= 0. {
                return Err("sections must advance along axis".into());
            }
            fixed
        };
        let up = unit(axis.cross(right))?;
        right = up.cross(axis);
        for j in 0..n {
            let (s, c) = (TAU * j as f64 / n as f64).sin_cos();
            grid.push(spine(i) + right * (section[3] * s) - up * (section[4] * c));
        }
    }
    Ok(grid)
}

fn build(part: &Value, parents: &HashMap<&str, Skin>) -> Result<Skin> {
    let p = &part["params"];
    let kind = string(part, "kind")?;
    if part.get("array").is_some() {
        return Err("name each organic part independently".into());
    }
    let earlier = |name: &str| {
        parents
            .get(name)
            .ok_or_else(|| format!("expected earlier skin {name}"))
    };
    match kind {
        "mirror" => {
            fields(p, &["of", "axis", "plane_m"])?;
            if ["origin", "rotation_deg", "attach"]
                .iter()
                .any(|k| part.get(k).is_some())
            {
                return Err("mirror in world coordinates only".into());
            }
            let other = earlier(string(p, "of")?)?;
            let axis = match p.get("axis").map(Value::as_str) {
                None | Some(Some("x")) => 0,
                Some(Some("y")) => 1,
                Some(Some("z")) => 2,
                _ => return Err("invalid mirror axis".into()),
            };
            let plane = scalar(p, "plane_m", 0.)?;
            // Reflect coordinates and reverse the ring traversal to restore winding.
            let mut grid = Vec::with_capacity(other.grid.len());
            for i in 0..other.rows() {
                for j in 0..other.n {
                    let mut v = other.at(i, other.n - j);
                    v[axis] = 2. * plane - v[axis];
                    grid.push(v);
                }
            }
            return Ok(Skin { n: other.n, grid });
        }
        "organic" => fields(
            p,
            &[
                "sections", "axis", "width", "profile", "ground_m", "segments", "steps",
            ],
        )?,
        "oval" => fields(p, &["radii", "ground_m", "segments", "steps"])?,
        "patch" => fields(p, &["span_uv", "thickness_m", "segments", "steps"])?,
        _ => return Err(format!("unknown skin {kind}")),
    }
    let n = count(p, "segments", 8, 48)?;
    let steps = count(p, "steps", 1, 6)?;
    let rows = if kind == "organic" {
        list(&p["sections"], 2)?.len()
    } else {
        5
    };
    if n > 512 || steps > 64 || rows > 250_000 / (steps * n) {
        return Err("expected 8..512 segments, 1..64 steps and <=250000 samples".into());
    }
    let yaw = scalar(part, "rotation_deg", 0.)?.to_radians();
    let mut origin = vector(part, "origin", V::ZERO)?;
    let mut basis = DMat3::from_rotation_z(yaw);
    let mut patch = None;
    if let Some(a) = part.get("attach") {
        if part.get("origin").is_some() {
            return Err("attach without absolute origin".into());
        }
        let parent = earlier(string(a, "parent")?)?;
        let uv = array(&a["uv"])?;
        if kind == "patch" {
            fields(a, &["parent", "uv"])?;
            let [w, h] = array(&p["span_uv"])?;
            let depth = positive(p, "thickness_m")?;
            if yaw != 0.
                || !(0. < w && w < 1.)
                || h <= 0.
                || uv[1] - 0.5 * h <= 0.
                || uv[1] + 0.5 * h >= 1.
            {
                return Err("patch requires positive span away from poles and no rotation".into());
            }
            patch = Some((parent, uv, w, h, depth));
        } else {
            fields(a, &["parent", "uv", "frame", "offset_m", "pin"])?;
            let (position, frame) = parent.sample(uv)?;
            match a.get("frame").map(Value::as_str) {
                None | Some(Some("normal")) => basis = frame * basis,
                Some(Some("world")) => (),
                _ => return Err("expected attachment frame normal or world".into()),
            }
            origin = position + frame.z_axis * scalar(a, "offset_m", 0.)?
                - basis * vector(a, "pin", V::ZERO)?;
        }
    } else if kind == "patch" {
        return Err("patch requires parent and uv".into());
    }
    let mut grid = if kind == "organic" {
        rings(p, n, steps)?
    } else {
        let radii = if kind == "oval" {
            point(&p["radii"])?
        } else {
            V::ONE
        };
        if radii.min_element() <= 0. {
            return Err("expected positive radii".into());
        }
        let mut grid = Vec::with_capacity((4 * steps + 1) * n);
        for i in 0..=4 * steps {
            let (z, r) = (PI * (i as f64 / (4 * steps) as f64 - 0.5)).sin_cos();
            let r = if i == 0 || i == 4 * steps { 0. } else { r };
            for j in 0..n {
                let (s, c) = (TAU * j as f64 / n as f64).sin_cos();
                let (x, y) = (r * s, -r * c);
                grid.push(if let Some((parent, [u, v], w, h, d)) = patch {
                    let (q, frame) = parent.sample([u + 0.5 * w * x, v + 0.5 * h * y])?;
                    q + frame.z_axis * (0.5 * d * z)
                } else {
                    V::new(x, y, z) * radii
                });
            }
        }
        grid
    };
    if patch.is_none() {
        for v in &mut grid {
            *v = origin + basis * *v;
        }
    }
    if let Some(z) = p.get("ground_m") {
        let shift = number(z)? - grid.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        for v in &mut grid {
            v.z += shift;
        }
    }
    Ok(Skin { n, grid })
}

pub(super) fn prepare<'a>(parts: &'a [Value]) -> Result<HashMap<&'a str, Mesh>> {
    let mut skins = HashMap::new();
    let mut samples = 0;
    for part in parts {
        let kind = string(part, "kind")?;
        if !is_skin(kind) {
            if part.get("attach").is_some() {
                return Err("attachments require organic, oval or patch".into());
            }
            continue;
        }
        let name = string(part, "name")?;
        let skin = build(part, &skins).map_err(|e| format!("{name}: {e}"))?;
        samples += skin.grid.len();
        if samples > MAX_TRIANGLES / 2 {
            return Err("excessive skin resolution".into());
        }
        if skins.insert(name, skin).is_some() {
            return Err(format!("duplicate skin {name}"));
        }
    }
    skins
        .into_iter()
        .map(|(name, skin)| {
            skin.mesh()
                .map(|m| (name, m))
                .map_err(|e| format!("{name}: {e}"))
        })
        .collect()
}
