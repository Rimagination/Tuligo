//! Deterministic studio proofs for static meshes. All coordinates are engineering Z up.
//! No window, device, network, model template, or persisted image cache.
use glam::{Vec2, Vec3};
use image::{
    imageops::{resize, FilterType},
    RgbImage,
};
use rayon::prelude::*;
use serde_json::Value;
use std::fs;

#[path = "glance/watercolor.rs"]
mod watercolor;

#[derive(Clone, Copy)]
struct Ortho {
    right: Vec3,
    up: Vec3,
    eye: Vec3,
    center: Vec3,
    scale: f32,
    w: usize,
    h: usize,
}
impl Ortho {
    fn fit(
        points: impl Iterator<Item = Vec3>,
        az: f32,
        el: f32,
        w: usize,
        h: usize,
        margin: f32,
    ) -> Self {
        let (s, c) = az.to_radians().sin_cos();
        let (z, r) = el.to_radians().sin_cos();
        let eye = Vec3::new(c * r, s * r, z);
        let right = Vec3::new(-s, c, 0.);
        let up = eye.cross(right);
        let mut low = Vec2::splat(f32::INFINITY);
        let mut high = -low;
        for p in points {
            let v = Vec2::new(p.dot(right), p.dot(up));
            low = low.min(v);
            high = high.max(v);
        }
        let mid = (low + high) * 0.5;
        let size = (high - low).max(Vec2::splat(1e-8));
        let scale = (w as f32 / size.x).min(h as f32 / size.y) * margin;
        Self {
            right,
            up,
            eye,
            center: right * mid.x + up * mid.y,
            scale,
            w,
            h,
        }
    }
    fn project(self, p: Vec3) -> Vec3 {
        let d = p - self.center;
        Vec3::new(
            self.w as f32 * 0.5 + self.scale * d.dot(self.right),
            self.h as f32 * 0.5 - self.scale * d.dot(self.up),
            d.dot(self.eye),
        )
    }
    fn plane(self, x: usize, y: usize) -> Vec3 {
        self.center + self.right * ((x as f32 + 0.5 - self.w as f32 * 0.5) / self.scale)
            - self.up * ((y as f32 + 0.5 - self.h as f32 * 0.5) / self.scale)
    }
}
#[derive(Clone, Copy)]
struct Hit {
    z: f32,
    face: u32,
    u: f32,
    v: f32,
}
const EMPTY: Hit = Hit {
    z: f32::NEG_INFINITY,
    face: u32::MAX,
    u: 0.,
    v: 0.,
};

const MIN_WEIGHT: f32 = -1e-6;

// Along a row u and v are monotone. If a weight still fails at the
// inner end of a block, it fails everywhere out to that side of the row.
fn trim_row(
    mut row: std::ops::Range<usize>,
    (u_increases, v_increases): (bool, bool),
    weights: impl Fn(usize) -> (f32, f32),
) -> std::ops::Range<usize> {
    const BLOCK: usize = 16;
    if row.len() < 2 * BLOCK {
        return row;
    }
    let outside = |x, left| {
        let (u, v) = weights(x);
        (u_increases == left && u < MIN_WEIGHT) || (v_increases == left && v < MIN_WEIGHT)
    };
    while row.len() >= BLOCK && outside(row.start + BLOCK - 1, true) {
        row.start += BLOCK;
    }
    while row.len() >= BLOCK && outside(row.end - BLOCK, false) {
        row.end -= BLOCK;
    }
    row
}

fn camera_hits(cam: Ortho, points: &[Vec3]) -> Vec<Hit> {
    let mut hits = vec![EMPTY; cam.w * cam.h];
    rasterize(
        cam,
        points,
        |_| true,
        |i, hit| {
            if hit.z > hits[i].z {
                hits[i] = hit;
            }
        },
    );
    hits
}

fn shadow_map(sun: Ortho, points: &[Vec3]) -> Vec<f32> {
    let mut depths = vec![f32::NEG_INFINITY; sun.w * sun.h];
    rasterize(
        sun,
        points,
        |_| true,
        |i, hit| {
            if hit.z > depths[i] {
                depths[i] = hit.z;
            }
        },
    );
    depths
}

fn rasterize(
    cam: Ortho,
    points: &[Vec3],
    keep: impl Fn(usize) -> bool,
    mut emit: impl FnMut(usize, Hit),
) {
    for (idx, t) in points.chunks_exact(3).enumerate() {
        if !keep(idx) {
            continue;
        }
        let a = cam.project(t[0]);
        let b = cam.project(t[1]);
        let c = cam.project(t[2]);
        let min = a.min(b).min(c);
        let max = a.max(b).max(c);
        let e = b - a;
        let f = c - a;
        let det = e.truncate().perp_dot(f.truncate());
        if det.abs() < 1e-8 {
            continue;
        }
        let xs = min.x.floor() as usize..(max.x.ceil() as usize).min(cam.w);
        // Signs of du/dx = f.y / det and dv/dx = -e.y / det.
        let increasing = ((f.y > 0.) == (det > 0.), (e.y < 0.) == (det > 0.));
        for y in min.y.floor() as usize..(max.y.ceil() as usize).min(cam.h) {
            let sy = y as f32 + 0.5 - a.y;
            let weights = |x: usize| {
                let sx = x as f32 + 0.5 - a.x;
                let u = (sx * f.y - sy * f.x) / det;
                let v = (sy * e.x - sx * e.y) / det;
                (u, v)
            };
            for x in trim_row(xs.clone(), increasing, weights) {
                let (u, v) = weights(x);
                if u < MIN_WEIGHT || v < MIN_WEIGHT || u + v > 1.000001 {
                    continue;
                }
                let z = a.z + e.z * u + f.z * v;
                emit(
                    y * cam.w + x,
                    Hit {
                        z,
                        face: idx as u32,
                        u,
                        v,
                    },
                );
            }
        }
    }
}

struct Tex(Vec<RgbImage>);
impl Tex {
    fn load(name: &str) -> Self {
        let mut im = image::load_from_memory(&fs::read(name).unwrap())
            .unwrap()
            .into_rgb8();
        let mut levels = Vec::new();
        while im.width() > 1 || im.height() > 1 {
            let next = resize(
                &im,
                (im.width() / 2).max(1),
                (im.height() / 2).max(1),
                FilterType::Triangle,
            );
            levels.push(im);
            im = next;
        }
        levels.push(im);
        Self(levels)
    }
    fn sample(&self, uv: Vec2, foot: f32) -> Vec3 {
        let dim = self.0[0].width().max(self.0[0].height()) as f32;
        let lod = (foot * dim).max(1.).log2().round() as usize;
        let img = &self.0[lod.min(self.0.len() - 1)];
        let (w, h) = (img.width() as i32, img.height() as i32);
        let x = uv.x * w as f32 - 0.5;
        let y = uv.y * h as f32 - 0.5;
        let (a, b) = (x.floor() as i32, y.floor() as i32);
        let (s, t) = (x - x.floor(), y - y.floor());
        let get = |u: i32, v: i32| {
            let p = img.get_pixel(u.rem_euclid(w) as u32, v.rem_euclid(h) as u32);
            Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 255.
        };
        get(a, b)
            .lerp(get(a + 1, b), s)
            .lerp(get(a, b + 1).lerp(get(a + 1, b + 1), s), t)
    }
}
struct Material {
    rgb: Option<usize>,
    normal: Option<usize>,
    mr: Option<usize>,
    rough: f32,
    metal: f32,
    strength: f32,
}
fn vec(row: &[f32]) -> Vec3 {
    Vec3::from_slice(row)
}
fn uv(row: &[f32]) -> Vec2 {
    Vec2::from_slice(&row[6..8])
}
fn shade_vertex(
    data: &[f32],
    points: &[Vec3],
    hit: Hit,
    mats: &[Material],
    tex: &[Tex],
    cam: Ortho,
) -> (Vec3, Vec3, f32, f32) {
    let i = hit.face as usize;
    let a = &data[36 * i..];
    let b = &a[12..];
    let c = &b[12..];
    let blend =
        |j| vec(&a[j..]) * (1. - hit.u - hit.v) + vec(&b[j..]) * hit.u + vec(&c[j..]) * hit.v;
    let m = &mats[a[11] as usize];
    let mut n = blend(3).normalize_or(Vec3::Z);
    if n.dot(cam.eye) < 0. {
        n = -n
    }
    let mut col = blend(8);
    let mut rough = m.rough;
    let mut metal = m.metal;
    if m.rgb.is_some() || m.normal.is_some() || m.mr.is_some() {
        let u = uv(b) - uv(a);
        let v = uv(c) - uv(a);
        let st = uv(a) + hit.u * u + hit.v * v;
        let ps = &points[3 * i..];
        let e = ps[1] - ps[0];
        let f = ps[2] - ps[0];
        let det = u.perp_dot(v);
        let area = e.cross(f).dot(cam.eye).abs().max(1e-10);
        let foot = (det.abs() / area).sqrt() / cam.scale;
        if let Some(index) = m.rgb {
            let color = tex[index].sample(st, foot);
            col *= color.powf(2.2);
        }
        if let Some(index) = m.mr {
            let t = tex[index].sample(st, foot);
            rough *= t.y;
            metal *= t.z;
        }
        if let Some(index) = m.normal {
            if det.abs() > 1e-10 {
                let tn = tex[index].sample(st, foot) * 2. - Vec3::ONE;
                let t = (e * v.y - f * u.y) / det;
                let t = (t - t.dot(n) * n).normalize_or_zero();
                let b = n.cross(t) * n.cross(t).dot((f * u.x - e * v.x) / det).signum();
                n = (n * tn.z + m.strength * (t * tn.x + b * tn.y)).normalize_or(n);
            }
        }
    }
    (n, col, rough.clamp(0.05, 1.), metal)
}
fn occlusion(sun: Ortho, map: &[f32], pos: Vec3, n: Vec3, samples: &[Vec2], floor: bool) -> f32 {
    let s = sun.project(pos);
    let bias = (0.9 + 1.8 * (1. - n.dot(sun.eye).abs())) / sun.scale;
    let radius = if floor { sun.scale * 0.007 } else { 1.75 };
    let mut count = 0;
    for d in samples {
        let q = s.truncate() + radius * *d;
        if q.x >= 0. && q.x < sun.w as f32 && q.y >= 0. && q.y < sun.h as f32 {
            let other = map[q.y as usize * sun.w + q.x as usize];
            if other > s.z + bias {
                count += 1
            }
        }
    }
    count as f32 / samples.len() as f32
}
#[allow(dead_code)] // Also compiled as an in-memory preview in the native CLI.
fn main() {
    let arg: Value = serde_json::from_slice(&fs::read("settings.json").unwrap()).unwrap();
    let buf = fs::read("scene.bin").unwrap();
    let data: &[f32] = bytemuck::cast_slice(&buf);
    render(&arg, data).save("proof.png").unwrap();
}

pub fn render(arg: &Value, data: &[f32]) -> RgbImage {
    let field = |k: &str| arg[k].as_f64().unwrap() as f32;
    let mut points: Vec<_> = data.chunks_exact(12).map(vec).collect();
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = -low;
    for &p in &points {
        low = low.min(p);
        high = high.max(p)
    }
    let size = (high - low).max_element().max(1e-12);
    let mid = (high + low) * 0.5;
    for p in &mut points {
        *p = (*p - mid) / size
    }
    let ground = (low.z - mid.z) / size;
    let samples = field("samples") as usize;
    let width = field("width") as usize * samples;
    let height = field("height") as usize * samples;
    let mut cam = Ortho::fit(
        points.iter().copied(),
        field("azimuth"),
        field("elevation"),
        width,
        height,
        arg["frame_fill"].as_f64().unwrap_or(0.87) as f32,
    );
    // Zoom before rasterization, while retaining off-frame shadow casters.
    if let Some(detail) = arg["detail"].as_array() {
        let x = detail[0].as_f64().unwrap() as f32 - 0.5;
        let y = detail[1].as_f64().unwrap() as f32 - 0.5;
        cam.center += (cam.right * (x * width as f32) - cam.up * (y * height as f32)) / cam.scale;
        cam.scale *= detail[2].as_f64().unwrap() as f32;
    }
    let res = width.clamp(768, 2048);
    let show_floor = arg["floor"].as_bool().unwrap() && cam.eye.z > 0.02;
    let exposure = field("exposure");
    let sky = Vec3::new(0.858, 0.883, 0.91);
    let textures: Vec<_> = arg["textures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| Tex::load(v.as_str().unwrap()))
        .collect();
    let mats: Vec<_> = arg["materials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let id = |k: &str| m[k].as_u64().map(|v| v as usize);
            Material {
                rgb: id("rgb"),
                normal: id("normal"),
                mr: id("mr"),
                rough: m["rough"].as_f64().unwrap() as f32,
                metal: m["metal"].as_f64().unwrap() as f32,
                strength: m["strength"].as_f64().unwrap() as f32,
            }
        })
        .collect();
    let camera = || camera_hits(cam, &points);
    let light = field("light");
    let full_sun = || Ortho::fit(points.iter().copied(), light, 52., res, res, 0.93);
    let shadows = |sun| (sun, shadow_map(sun, &points));
    let (hits, (sun, map)) = if arg["detail"].is_array() {
        // A detail view fits the light to the visible receivers but still
        // casts shadows from geometry outside the camera's frame.
        let hits = camera();
        let sun = if hits.iter().any(|h| h.face != u32::MAX) {
            let visible = hits
                .iter()
                .enumerate()
                .filter(|(_, h)| h.face != u32::MAX)
                .map(|(i, h)| cam.plane(i % width, i / width) + cam.eye * h.z);
            Ortho::fit(visible, light, 52., res, res, 0.93)
        } else {
            full_sun()
        };
        (hits, shadows(sun))
    } else {
        rayon::join(camera, || shadows(full_sun()))
    };
    let kernel: Vec<_> = (0..32)
        .map(|i| Vec2::from_angle(i as f32 * 2.399963) * ((i as f32 + 0.5) / 32.).sqrt())
        .collect();
    if arg["style"] == "watercolor" {
        let pixels = watercolor::paint(
            arg, data, &points, cam, sun, &hits, &map, &mats, &textures, &kernel, ground,
            show_floor,
        );
        return resolve(pixels, width, height, samples);
    }
    let mut pixels = vec![0u8; width * height * 3];
    pixels
        .par_chunks_exact_mut(3)
        .enumerate()
        .for_each(|(i, out)| {
            let x = i % width;
            let y = i / width;
            let h = hits[i];
            let p = cam.plane(x, y);
            let color = if h.face == u32::MAX {
                let mut shade = 0.;
                if show_floor {
                    let point = p + cam.eye * ((ground - p.z) / cam.eye.z);
                    shade = occlusion(sun, &map, point, Vec3::Z, &kernel, true);
                }
                let dx = x as f32 / width as f32 - 0.48;
                let dy = y as f32 / height as f32 - 0.47;
                sky * (1.04 - 0.27 * (dx * dx + dy * dy)) * (1. - 0.48 * shade)
            } else {
                let pos = p + cam.eye * h.z;
                let (n, albedo, rough, metal) =
                    shade_vertex(data, &points, h, &mats, &textures, cam);
                let direct = n.dot(sun.eye).max(0.)
                    * (1. - occlusion(sun, &map, pos, n, &kernel[..12], false));
                let diffuse = Vec3::new(1.03, 0.985, 0.925) * direct * 1.12
                    + Vec3::new(0.82, 0.90, 1.) * (0.31 + 0.14 * n.z)
                    + Vec3::splat(0.10 * n.dot(cam.eye).max(0.));
                let halfway = (sun.eye + cam.eye).normalize_or(n);
                let spec = n.dot(halfway).max(0.).powf(2. / (rough * rough)) * direct
                    / (rough * rough + 0.04);
                let f0 = Vec3::splat(0.04).lerp(albedo, metal);
                let reflection = 0.20 + 0.70 * (n * 2. * n.dot(cam.eye) - cam.eye).z.abs();
                let lit = ((1. - metal) * albedo * diffuse
                    + f0 * (spec + reflection * (0.25 + metal)))
                    * exposure;
                lit / (0.88 + 0.40 * lit)
            };
            let v = (color.clamp(Vec3::ZERO, Vec3::ONE).powf(1. / 2.2) * 255. + 0.5).to_array();
            out.copy_from_slice(&[v[0] as u8, v[1] as u8, v[2] as u8]);
        });
    resolve(pixels, width, height, samples)
}

fn resolve(pixels: Vec<u8>, width: usize, height: usize, samples: usize) -> RgbImage {
    let img = RgbImage::from_raw(width as u32, height as u32, pixels).unwrap();
    if samples == 1 {
        img
    } else {
        resize(
            &img,
            (width / samples) as u32,
            (height / samples) as u32,
            FilterType::Lanczos3,
        )
    }
}

#[test]
fn thin_triangles_preserve_edge_pixels_and_nearest_depth() {
    let cam = Ortho {
        right: Vec3::X,
        up: Vec3::Y,
        eye: Vec3::Z,
        center: Vec3::ZERO,
        scale: 1.,
        w: 128,
        h: 96,
    };
    // In screen space the wedge spans x <= y <= 33x/32. Its lower
    // edge passes through pixel centers and its far end is off screen.
    let a = Vec3::new(-64., 48., 0.);
    let b = Vec3::new(64., -80., 0.);
    let c = Vec3::new(64., -84., 0.);
    for [p, q] in [[b, c], [c, b]] {
        let points = [a + Vec3::Z, p + Vec3::Z, q + Vec3::Z, a, q, p];
        let hits = camera_hits(cam, &points);
        let depths = shadow_map(cam, &points);
        for (i, hit) in hits.iter().enumerate() {
            let x = (i % cam.w) as f32 + 0.5;
            let y = (i / cam.w) as f32 + 0.5;
            let inside = x <= y && 32. * y <= 33. * x;
            let z = if inside { 1. } else { f32::NEG_INFINITY };
            assert_eq!(hit.face, if inside { 0 } else { u32::MAX }, "{x}, {y}");
            assert_eq!(hit.z, z, "{x}, {y}");
            assert_eq!(depths[i], z, "{x}, {y}");
        }
    }
}
