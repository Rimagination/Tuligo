//! Hidden-line turntables and assembly previews for Tuligo's world cameras.
//! Read packed XYZ triangles once. Each pose carries eye, basis, focal length in pixels,
//! and XYZ translation plus accent intensity per part. Outputs raw BGR24 frames.
//! MES2 also accepts a row-major 3x3 linear transform, display mode and edge gain
//! after each pose. Modes 1..4 display solid, normal, unlit and dark studio passes.
//! Deliberately limited to exterior views. Reject faces crossing the camera plane.
use std::io::{self, Read, Write};
type V = [f32; 3];
fn u32le(r: &mut impl Read) -> u32 {
    let mut b = [0; 4];
    r.read_exact(&mut b).unwrap();
    u32::from_le_bytes(b)
}
fn scalar(r: &mut impl Read) -> f32 {
    let x = f32::from_bits(u32le(r));
    assert!(x.is_finite());
    x
}
fn vec3(r: &mut impl Read) -> V {
    [scalar(r), scalar(r), scalar(r)]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross2(a: V, b: V) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}
fn norm2(a: V) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}
fn blend(a: V, b: V, k: f32) -> V {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}
#[derive(Clone, Copy)]
struct Style {
    linear: [V; 3],
    mode: i32,
    edge: f32,
}
impl Style {
    fn transform(&self, p: V) -> V {
        self.linear.map(|row| dot(row, p))
    }
    fn shade(&self, face: [V; 3], dir: V, accent: f32) -> V {
        let u = sub(face[1], face[0]);
        let v = sub(face[2], face[0]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            cross2(u, v),
        ];
        let k = if dot(n, dir) > 0. { -1. } else { 1. } / dot(n, n).max(1e-24).sqrt();
        let n = n.map(|x| x * k);
        let l = dot(n, [-0.46, -0.38, 0.80]) * 0.46 + 0.51;
        match self.mode {
            2 => [n[2], n[1], n[0]].map(|v| 126. + 116. * v),
            3 => blend([255., 225., 148.], [63., 170., 255.], accent),
            4 => blend([24., 15., 8.], [95., 65., 37.], l),
            _ => blend(
                [84., 59., 41.],
                blend([237., 226., 207.], [90., 176., 251.], accent),
                l,
            ),
        }
    }
}
struct Camera {
    eye: V,
    right: V,
    up: V,
    dir: V,
    focus: f32,
}
struct View<'a> {
    w: usize,
    h: usize,
    first: usize,
    scale: f32,
    buffer: &'a mut [u8],
    depth: &'a mut [f32],
}
impl View<'_> {
    fn backing(&mut self, c: &Camera) {
        let (w, h) = (self.w, self.h);
        self.depth.fill(0.);
        for y in self.first..self.first + self.depth.len() / w {
            let yy = (h as f32 * 0.5 - y as f32 - 0.5) / c.focus;
            for x in 0..w {
                let xx = (x as f32 + 0.5 - w as f32 * 0.5) / c.focus;
                let mut a = (1.0 - 1.42 * xx * xx - 3.1 * yy * yy).max(0.);
                let ray: V = std::array::from_fn(|k| c.dir[k] + c.right[k] * xx + c.up[k] * yy);
                if ray[2] < -0.001 {
                    let d = -c.eye[2] / ray[2];
                    let u = (c.eye[0] + d * ray[0]) * 0.1;
                    let v = (c.eye[1] + d * ray[1]) * 0.1;
                    let fall = 1. / (1. + (u * u + v * v) * 0.009);
                    let l = (u - u.round())
                        .abs()
                        .min((v - v.round()).abs() * ray[2].abs());
                    let g = (1. - l * c.focus / (0.149 * d)).clamp(0., 1.);
                    a += fall * (0.18 + g * 1.21);
                }
                self.pixel(
                    (y - self.first) * w + x,
                    blend([14., 8., 4.], [45., 28., 13.], a),
                );
            }
        }
    }
    fn pixel(&mut self, i: usize, v: V) {
        self.buffer[i * 3..i * 3 + 3].copy_from_slice(&v.map(|x| x as u8));
    }
    fn render(
        &mut self,
        c: &Camera,
        xyz: &[[V; 3]],
        offset: V,
        highlight: f32,
        style: Option<Style>,
    ) {
        let (w, h) = (self.w, self.h);
        let eye = sub(c.eye, offset);
        for tri in xyz {
            let face = match style {
                Some(s) => tri.map(|p| s.transform(p)),
                None => *tri,
            };
            let [a, b, d] = face.map(|p| {
                let q = sub(p, eye);
                let inv = 1. / dot(q, c.dir);
                [
                    w as f32 * 0.5 + c.focus * dot(q, c.right) * inv,
                    h as f32 * 0.5 - c.focus * dot(q, c.up) * inv,
                    inv,
                ]
            });
            if a[2] <= 0. || b[2] <= 0. || d[2] <= 0. {
                continue;
            }
            let x0 = (a[0].min(b[0]).min(d[0])) as usize;
            let x1 = (a[0].max(b[0]).max(d[0]).ceil() as usize).min(w);
            let y0 = ((a[1].min(b[1]).min(d[1])) as usize).max(self.first);
            let y1 =
                (a[1].max(b[1]).max(d[1]).ceil() as usize).min(self.first + self.depth.len() / w);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let ab = sub(b, a);
            let ad = sub(d, a);
            let area = cross2(ab, ad);
            if area.abs() < 0.009 {
                continue;
            }
            let den = area.recip();
            let heights = [norm2(sub(b, d)), norm2(ad), norm2(ab)].map(|l| area.abs() / l);
            let mut light = blend([224., 177., 111.], [67., 179., 255.], highlight);
            let atten = (area.abs().sqrt() / self.scale * 0.075).clamp(0.32, 1.);
            let mut base = blend([39., 23., 12.], [81., 51., 28.], (0.1 + 7. * a[2]).min(1.));
            if let Some(s) = style {
                if s.mode > 0 {
                    base = s.shade(face, c.dir, highlight);
                }
                light = blend(base, light, s.edge);
            }
            light = blend(base, light, atten);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = [x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1], 0.];
                    let u = cross2(p, ad) * den;
                    let v = cross2(ab, p) * den;
                    let t = 1. - u - v;
                    if t < 0. || u < 0. || v < 0. {
                        continue;
                    }
                    let id = (y - self.first) * w + x;
                    let z = t * a[2] + u * b[2] + v * d[2];
                    if z < self.depth[id] {
                        continue;
                    }
                    self.depth[id] = z;
                    let dst = (t * heights[0]).min(u * heights[1]).min(v * heights[2]) / self.scale;
                    self.pixel(id, blend(base, light, ((0.92 - dst) * 1.5).clamp(0., 1.)));
                }
            }
        }
    }
    fn edges(&mut self) {
        for y in 1..self.h - 1 {
            for x in 1..self.w - 1 {
                let id = y * self.w + x;
                let z = self.depth[id];
                if z == 0. {
                    continue;
                }
                let lo = self.depth[id - 1]
                    .min(self.depth[id + 1])
                    .min(self.depth[id - self.w])
                    .min(self.depth[id + self.w]);
                if lo < z * 0.964 {
                    self.pixel(id, [251., 233., 187.]);
                }
            }
        }
    }
}
fn main() {
    let mut r = io::BufReader::new(io::stdin().lock());
    let mut out = io::BufWriter::new(io::stdout().lock());
    let version = u32le(&mut r);
    assert!(matches!(version, 0x3153454d | 0x3253454d));
    let [w, h, parts, frames] = std::array::from_fn(|_| u32le(&mut r) as usize);
    let scale = scalar(&mut r);
    assert!(w > 0 && h > 0 && w <= 8192 && h <= 8192 && parts <= 32768 && scale > 0.);
    let mut budget = 12_000_000usize;
    let objects: Vec<Vec<[V; 3]>> = (0..parts)
        .map(|_| {
            let n = u32le(&mut r) as usize;
            budget = budget.checked_sub(n).expect("Mesh too large");
            (0..n)
                .map(|_| std::array::from_fn(|_| vec3(&mut r)))
                .collect()
        })
        .collect();
    let mut buffer = vec![0; w * h * 3];
    let mut depth = vec![0.; w * h];
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(6);
    let rows = h.div_ceil(if w * h > 1_000_000 { workers } else { 1 });
    for _ in 0..frames {
        let c = Camera {
            eye: vec3(&mut r),
            right: vec3(&mut r),
            up: vec3(&mut r),
            dir: vec3(&mut r),
            focus: scalar(&mut r),
        };
        let mut draws = Vec::with_capacity(parts);
        for part in &objects {
            let offset = vec3(&mut r);
            let strength = scalar(&mut r);
            let style = if version == 0x3253454d {
                let linear = std::array::from_fn(|_| vec3(&mut r));
                let mode = scalar(&mut r) as i32;
                let edge = scalar(&mut r).clamp(0., 1.);
                if mode < 0 {
                    continue;
                }
                assert!(mode <= 4);
                Some(Style { linear, mode, edge })
            } else {
                None
            };
            draws.push((part, offset, strength, style));
        }
        // Each worker owns disjoint rows. Keep world projection, draw order and
        // depth comparisons identical, then trace silhouettes across band seams.
        std::thread::scope(|scope| {
            for (band, (rgb, z)) in buffer
                .chunks_mut(w * rows * 3)
                .zip(depth.chunks_mut(w * rows))
                .enumerate()
            {
                let (cam, draws) = (&c, &draws);
                scope.spawn(move || {
                    let mut tile = View {
                        w,
                        h,
                        scale,
                        first: band * rows,
                        buffer: rgb,
                        depth: z,
                    };
                    tile.backing(cam);
                    for &(part, offset, strength, style) in draws {
                        tile.render(cam, part, offset, strength, style);
                    }
                });
            }
        });
        let mut screen = View {
            w,
            h,
            scale,
            first: 0,
            buffer: &mut buffer,
            depth: &mut depth,
        };
        screen.edges();
        out.write_all(screen.buffer).unwrap();
        out.flush().unwrap();
    }
}
