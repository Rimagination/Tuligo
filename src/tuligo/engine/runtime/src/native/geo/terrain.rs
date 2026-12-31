//! WGS84 geodetic -> local ENU. The planar grid is only used for clipping.
//! Each output vertex is mapped back to the ellipsoid, including curvature.
use super::*;

const A: f64 = 6378137.;
const E2: f64 = 0.0066943799901413165;
fn ecef(ll: P, h: f64) -> V {
    let (s, c) = ll.y.to_radians().sin_cos();
    let (u, v) = ll.x.to_radians().sin_cos();
    let n = A / (1. - E2 * s * s).sqrt();
    V::new((n + h) * c * v, (n + h) * c * u, (n * (1. - E2) + h) * s)
}

pub(super) struct Frame {
    pub center: P,
    scale: P,
    pub half: P,
    pub transform: glam::DMat4,
    offset: f64,
}
impl Frame {
    pub fn new(b: [f64; 4], offset: f64) -> Result<Self> {
        let [w, s, e, n] = b;
        if !(w >= -180.
            && w < e
            && e <= 180.
            && s >= -85.
            && s < n
            && n <= 85.
            && offset.abs() <= 1000.)
        {
            return Err(
                "Expected [west,south,east,north] in WGS84 degrees and a valid vertical offset"
                    .into(),
            );
        }
        let center = P::new((w + e) * 0.5, (s + n) * 0.5);
        let (a, b) = center.x.to_radians().sin_cos();
        let (u, v) = center.y.to_radians().sin_cos();
        let k = 1. - E2 * u * u;
        let scale = P::new(v, (1. - E2) / k) * (A / k.sqrt() * std::f64::consts::PI / 180.);
        let half = P::new(e - w, n - s) * scale * 0.5;
        if half.min_element() < 0.5 || half.max_element() > 50000. {
            return Err("Use a district 1 m to 100 km across".into());
        }
        let east = V::new(-a, b, 0.);
        let up = V::new(v * b, v * a, u);
        let transform = glam::DMat4::from_cols(
            east.extend(0.),
            up.cross(east).extend(0.),
            up.extend(0.),
            ecef(center, offset).extend(1.),
        );
        Ok(Self {
            center,
            scale,
            half,
            transform,
            offset,
        })
    }
    pub fn xy(&self, ll: P) -> P {
        (ll - self.center) * self.scale
    }
    pub(super) fn ll(&self, p: P) -> P {
        self.center + p / self.scale
    }
    pub fn enu(&self, p: P, h: f64) -> V {
        let d = ecef(self.ll(p), h + self.offset) - self.transform.w_axis.truncate();
        glam::DMat3::from_mat4(self.transform).transpose() * d
    }
}

pub(super) struct Dem {
    pub roads: Option<grade::Corridors>,
    origin: P,
    step: f64,
    cols: usize,
    rows: usize,
    data: Vec<f64>,
}
impl Dem {
    pub fn parse(src: &str, frame: &Frame) -> Result<Self> {
        let mut parts = src
            .trim_start_matches('\u{feff}')
            .split_whitespace()
            .peekable();
        let mut header = BTreeMap::new();
        while parts
            .peek()
            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
        {
            let key = parts.next().unwrap().to_lowercase();
            let val = parts
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or("Bad DEM header")?;
            if header.insert(key, val).is_some() {
                return Err("Repeated DEM field".into());
            }
        }
        let get = |k: &str| {
            header
                .get(k)
                .copied()
                .ok_or_else(|| format!("Missing DEM {k}"))
        };
        let dim = |k: &str| -> Result<usize> {
            let x = get(k)?;
            if x.fract() != 0. || !(2.0..=100000.).contains(&x) {
                return Err(format!("Bad DEM {k}"));
            }
            Ok(x as usize)
        };
        let (cols, rows, step) = (dim("ncols")?, dim("nrows")?, get("cellsize")?);
        if step <= 0. || step > 1. || cols * rows > 32_000_000 {
            return Err("Invalid or excessive DEM dimensions".into());
        }
        let base = |axis: &str| {
            get(&format!("{axis}llcenter"))
                .or_else(|_| get(&format!("{axis}llcorner")).map(|v| v + step * 0.5))
        };
        let origin = P::new(base("x")?, base("y")?);
        let end = origin + P::new((cols - 1) as f64, (rows - 1) as f64) * step;
        if (frame.ll(-frame.half) - origin).min_element() < -step * 0.500001
            || (end - frame.ll(frame.half)).min_element() < -step * 0.500001
        {
            return Err("DEM does not cover the requested bounds".into());
        }
        let nodata = header.get("nodata_value").copied().unwrap_or(-9999.);
        let mut data = Vec::new();
        for s in parts {
            let v = s.parse::<f64>().map_err(error)?;
            if !(-12000.0..=10000.).contains(&v) || v == nodata || data.len() >= cols * rows {
                return Err(
                    "Invalid DEM sample, NoData or excess data; fill gaps before import".into(),
                );
            }
            data.push(v);
        }
        if data.len() != cols * rows {
            return Err("Incomplete DEM grid".into());
        }
        Ok(Self {
            origin,
            roads: None,
            cols,
            rows,
            step,
            data,
        })
    }
    pub fn sample(&self, frame: &Frame, p: P) -> f64 {
        let last = P::new((self.cols - 1) as f64, (self.rows - 1) as f64);
        let uv = ((frame.ll(p) - self.origin) / self.step).clamp(P::ZERO, last);
        let x = (uv.x as usize).min(self.cols - 2);
        let y = (uv.y as usize).min(self.rows - 2);
        let row = |i: usize| {
            let j = (self.rows - 1 - i) * self.cols + x;
            self.data[j] + (self.data[j + 1] - self.data[j]) * (uv.x - x as f64)
        };
        row(y) + (row(y + 1) - row(y)) * (uv.y - y as f64)
    }
}

// Tile-local sampling. One consistent diagonal for both terrain and draped vectors.
pub(super) struct Grid {
    pub lo: P,
    pub step: P,
    pub n: usize,
    pub heights: Vec<f64>,
}
impl Grid {
    pub fn new(frame: &Frame, dem: &Dem, lo: P, hi: P, n: usize) -> Self {
        let step = (hi - lo) / n as f64;
        let heights = (0..=n)
            .flat_map(|j| {
                (0..=n).map(move |i| {
                    let p = lo + P::new(i as f64, j as f64) * step;
                    let z = dem.sample(frame, p);
                    dem.roads.as_ref().map_or(z, |roads| roads.height(p, z))
                })
            })
            .collect();
        Self {
            lo,
            step,
            n,
            heights,
        }
    }
    pub fn point(&self, i: usize, j: usize) -> V {
        (self.lo + P::new(i as f64, j as f64) * self.step)
            .extend(self.heights[j * (self.n + 1) + i])
    }
    pub fn height(&self, p: P) -> f64 {
        let uv = ((p - self.lo) / self.step).clamp(P::ZERO, P::splat(self.n as f64));
        let i = (uv.x as usize).min(self.n - 1);
        let j = (uv.y as usize).min(self.n - 1);
        let a = self.point(i, j).z;
        let d = self.point(i + 1, j + 1).z;
        let (x, y) = (uv.x - i as f64, uv.y - j as f64);
        if x > y {
            a * (1. - x) + self.point(i + 1, j).z * (x - y) + d * y
        } else {
            a * (1. - y) + self.point(i, j + 1).z * (y - x) + d * x
        }
    }
}
