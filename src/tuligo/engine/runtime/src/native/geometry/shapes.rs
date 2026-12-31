use super::*;
use std::f64::consts::TAU;

#[derive(Default)]
pub(super) struct Mesh {
    pub points: Vec<V>,
    pub indices: Vec<u32>,
}
fn unit(x: V) -> Result<V> {
    x.try_normalize()
        .ok_or_else(|| "degenerate surface or path".into())
}

impl Mesh {
    pub fn normals(&self) -> Result<Vec<V>> {
        let mut normals = vec![V::ZERO; self.points.len()];
        for tri in self.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| self.points[i as usize]);
            let n = (b - a).cross(c - a);
            for &i in tri {
                normals[i as usize] += n;
            }
        }
        normals.into_iter().map(unit).collect()
    }
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.indices.extend([a, b, c, a, c, d]);
    }
    fn block(&mut self, center: V, x: V, y: V, z: V) {
        // Keep sharp edges independent of the smoothed rings.
        for (u, v, w) in [(x, y, z), (y, z, x), (z, x, y)] {
            for s in [-1., 1.] {
                let i = self.points.len() as u32;
                for (a, b) in [(-s, -1.), (s, -1.), (s, 1.), (-s, 1.)] {
                    self.points.push(center + (a * u + b * v + s * w) * 0.5);
                }
                self.quad(i, i + 1, i + 2, i + 3);
            }
        }
    }
    pub(super) fn grid(
        &mut self,
        rows: usize,
        cols: usize,
        closed: bool,
        caps: bool,
        mut sample: impl FnMut(usize, usize) -> V,
    ) -> Result<()> {
        if self.points.len() + (rows + 2) * cols + 2 > MAX_VERTICES {
            return Err("reduce surface resolution".into());
        }
        let first = self.points.len();
        for j in 0..rows {
            for i in 0..cols {
                self.points.push(sample(j, i));
            }
        }
        for j in 0..rows - 1 {
            let base = (first + j * cols) as u32;
            for i in 0..if closed { cols } else { cols - 1 } {
                let a = base + i as u32;
                let b = base + ((i + 1) % cols) as u32;
                self.quad(a, b, b + cols as u32, a + cols as u32);
            }
        }
        if caps {
            for j in [0, rows - 1] {
                let start = first + j * cols;
                let c = self.points.len() as u32;
                let center =
                    self.points[start..start + cols].iter().copied().sum::<V>() / cols as f64;
                self.points.push(center);
                self.points.extend_from_within(start..start + cols);
                for i in 0..cols {
                    let a = c + 1 + i as u32;
                    let b = c + 1 + ((i + 1) % cols) as u32;
                    self.indices
                        .extend(if j == 0 { [c, b, a] } else { [c, a, b] });
                }
            }
        }
        Ok(())
    }
}

fn samples(n: usize, sub: usize) -> Result<usize> {
    if n < 2 || n > MAX_VERTICES / sub {
        return Err("invalid curve size or resolution".into());
    }
    Ok((n - 1) * sub + 1)
}
// Cubic Hermite with one-sided endpoint tangents, matching modeling.curve.
pub(super) fn spline<const N: usize>(p: &[[f64; N]], sub: usize, k: usize) -> [f64; N] {
    let i = k / sub;
    if k.is_multiple_of(sub) {
        return p[i];
    }
    let t = (k % sub) as f64 / sub as f64;
    let h = t * t * (3. - 2. * t);
    std::array::from_fn(|j| {
        let slope = |ix: usize| {
            let left = ix.saturating_sub(1);
            let right = (ix + 1).min(p.len() - 1);
            (p[right][j] - p[left][j]) / (right - left) as f64
        };
        p[i][j] * (1. - h)
            + p[i + 1][j] * h
            + t * (1. - t) * ((1. - t) * slope(i) - t * slope(i + 1))
    })
}
fn ring(i: usize, n: usize) -> (f64, f64) {
    let a = TAU * i as f64 / n as f64;
    (a.cos(), a.sin())
}

fn profile(m: &mut Mesh, p: &Value, kind: &str) -> Result<()> {
    let (path, sub, seg) = if kind == "loft" {
        fields(p, &["segments", "subdivisions", "sections", "caps"])?;
        let sec = list(&p["sections"], 2)?;
        let sub = count(p, "subdivisions", 1, 1)?;
        let seg = count(p, "segments", 3, 64)?;
        let dim = list(&sec[0], 2)?.len();
        if samples(sec.len(), sub)? > MAX_VERTICES / seg {
            return Err("reduce loft resolution".into());
        }
        let mut path = Vec::new();
        for row in sec {
            path.push(if dim == 2 {
                let [z, r] = array(row)?;
                [z, 0., 0., r, r]
            } else {
                array(row)?
            });
        }
        (path, sub, seg)
    } else {
        fields(p, &["height", "radius", "segments"])?;
        let r = positive(p, "radius")?;
        let h = positive(p, "height")?;
        (
            vec![[0., 0., 0., r, r], [h, 0., 0., r, r]],
            1,
            count(p, "segments", 3, 32)?,
        )
    };
    let caps = p
        .get("caps")
        .map_or(Ok(true), |x| x.as_bool().ok_or("expected boolean caps"))?;
    let mut levels = Vec::new();
    let mut prev = f64::NEG_INFINITY;
    for i in 0..samples(path.len(), sub)? {
        let a = spline(&path, sub, i);
        if a[0] <= prev || a[3] <= 0. || a[4] <= 0. {
            return Err(
                "loft needs increasing heights and positive radii including interpolated levels"
                    .into(),
            );
        }
        prev = a[0];
        levels.push(a);
    }
    m.grid(levels.len(), seg, true, caps, |j, i| {
        let [z, x, y, rx, ry] = levels[j];
        let (c, s) = ring(i, seg);
        V::new(x + rx * c, y + ry * s, z)
    })
}

fn sweep(m: &mut Mesh, p: &Value) -> Result<()> {
    fields(p, &["path", "radius", "segments", "subdivisions", "caps"])?;
    let seg = count(p, "segments", 3, 12)?;
    let sub = count(p, "subdivisions", 1, 1)?;
    let r = positive(p, "radius")?;
    let caps = p
        .get("caps")
        .map_or(Ok(true), |x| x.as_bool().ok_or("expected boolean caps"))?;
    let path = list(&p["path"], 2)?;
    let n = samples(path.len(), sub)?;
    if n > MAX_VERTICES / seg {
        return Err("reduce sweep resolution".into());
    }
    let control: Vec<[f64; 3]> = path.iter().map(array).collect::<Result<_>>()?;
    let pts: Vec<_> = (0..n)
        .map(|i| V::from_array(spline(&control, sub, i)))
        .collect();
    let d = pts
        .windows(2)
        .map(|x| unit(x[1] - x[0]))
        .collect::<Result<Vec<_>>>()?;
    let mut frames = Vec::new();
    let mut u = V::ZERO;
    for i in 0..n {
        let t = unit(d[i.saturating_sub(1)] + d[i.min(n - 2)])?;
        if i == 0 || t.dot(u).abs() > 0.999999 {
            let a = t.abs();
            u = if a.x == a.min_element() {
                V::X
            } else if a.y <= a.z {
                V::Y
            } else {
                V::Z
            };
        }
        u = unit(u - t * t.dot(u))?;
        frames.push((u, t.cross(u)));
    }
    m.grid(n, seg, true, caps, |j, i| {
        let (c, s) = ring(i, seg);
        pts[j] + r * (frames[j].0 * c + frames[j].1 * s)
    })
}

fn railing(m: &mut Mesh, p: &Value) -> Result<()> {
    fields(
        p,
        &[
            "radius",
            "spacing",
            "height",
            "post_width",
            "rail_radius",
            "start_deg",
            "end_deg",
            "levels",
        ],
    )?;
    let r = positive(p, "radius")?;
    let spacing = positive(p, "spacing")?;
    let h = positive(p, "height")?;
    let w = scalar(p, "post_width", 0.08)?;
    let rail = scalar(p, "rail_radius", 0.04)?;
    let start = scalar(p, "start_deg", 0.)?;
    let span = scalar(p, "end_deg", 360.)? - start;
    let a = span.to_radians();
    let n = (r * a / spacing).max(span / 90.).ceil() as usize;
    if !(0. < span && span <= 360.)
        || n == 0
        || n > MAX_VERTICES / 24
        || rail <= 0.
        || w <= 0.
        || w >= 2. * r * (a / (2. * n as f64)).sin()
    {
        return Err("invalid arc, post spacing or rail dimensions".into());
    }
    let open = span < 360.;
    let dir = |j: usize| {
        let t = start.to_radians() + j as f64 * a / n as f64;
        V::new(t.cos(), t.sin(), 0.)
    };
    for j in 0..n + usize::from(open) {
        m.block(dir(j) * r + V::Z * h * 0.5, V::X * w, V::Y * w, V::Z * h);
    }
    let default = json!([0.5, 1.0]);
    for level in list(p.get("levels").unwrap_or(&default), 0)? {
        let k = number(level)?;
        if k <= 0. || k > 1. {
            return Err("rail levels must be in (0,1]".into());
        }
        m.grid(n + 1, 8, true, open, |j, i| {
            let (c, s) = ring(i, 8);
            dir(j) * (r + rail * c) + V::Z * (h * k - rail * s)
        })?;
    }
    Ok(())
}

fn surface(m: &mut Mesh, p: &Value, relief: bool) -> Result<()> {
    let (grid, sub) = if relief {
        fields(p, &["heights", "size", "depth", "plane"])?;
        (list(&p["heights"], 2)?, 1)
    } else {
        fields(p, &["grid", "subdivisions", "duplex", "thickness_m"])?;
        (list(&p["grid"], 2)?, count(p, "subdivisions", 1, 1)?)
    };
    let w = list(&grid[0], 2)?.len();
    let (rows, cols) = (samples(grid.len(), sub)?, samples(w, sub)?);
    if rows > MAX_VERTICES / cols
        || grid
            .iter()
            .any(|row| row.as_array().map(Vec::len) != Some(w))
    {
        return Err("expected a rectangular surface under 2M samples".into());
    }
    if relief {
        let [width, height] = array(&p["size"])?;
        let depth = positive(p, "depth")?;
        let xz = match p.get("plane").map(Value::as_str) {
            None | Some(Some("xy")) => false,
            Some(Some("xz")) => true,
            _ => return Err("expected xy or xz plane".into()),
        };
        if width <= 0. || height <= 0. {
            return Err("expected positive relief size".into());
        }
        let mut heights = Vec::new();
        for row in grid {
            for v in list(row, w)? {
                let z = number(v)?;
                if !(0.0..=1.0).contains(&z) {
                    return Err("height outside [0,1]".into());
                }
                heights.push(z * depth);
            }
        }
        return m.grid(rows, cols, false, false, |j, i| {
            let x = width * (i as f64 / (cols - 1) as f64 - 0.5);
            let y = height * j as f64 / (rows - 1) as f64;
            let z = heights[j * cols + i];
            if xz {
                V::new(x, -z, y)
            } else {
                V::new(x, y, z)
            }
        });
    }
    let mut columns = vec![Vec::new(); cols];
    for row in grid {
        let controls: Vec<[f64; 3]> = list(row, 2)?.iter().map(array).collect::<Result<_>>()?;
        for (i, column) in columns.iter_mut().enumerate() {
            column.push(spline(&controls, sub, i));
        }
    }
    m.grid(rows, cols, false, false, |j, i| {
        V::from_array(spline(&columns[i], sub, j))
    })
}

pub(super) fn build(kind: &str, p: &Value) -> Result<Mesh> {
    let mut m = Mesh::default();
    match kind {
        "box" => {
            fields(p, &["size"])?;
            let size = point(&p["size"])?;
            if size.min_element() <= 0. {
                return Err("box needs positive size".into());
            }
            m.block(
                V::Z * size.z * 0.5,
                V::X * size.x,
                V::Y * size.y,
                V::Z * size.z,
            );
        }
        "beam" => {
            fields(p, &["a", "b", "width", "depth"])?;
            let a = point(&p["a"])?;
            let b = point(&p["b"])?;
            let w = positive(p, "width")?;
            let d = scalar(p, "depth", w)?;
            if d <= 0. {
                return Err("beam needs positive depth".into());
            }
            let u = unit(b - a)?;
            let v = unit((if u.y.abs() < 0.97 { V::Y } else { V::X }).cross(u))?;
            m.block((a + b) * 0.5, b - a, v * w, u.cross(v) * d);
        }
        "column" | "cylinder" | "loft" => profile(&mut m, p, kind)?,
        "sweep" => sweep(&mut m, p)?,
        "railing" => railing(&mut m, p)?,
        "surface" | "relief" => surface(&mut m, p, kind == "relief")?,
        _ => return Err(format!("unsupported native part kind: {kind}")),
    }
    Ok(m)
}
