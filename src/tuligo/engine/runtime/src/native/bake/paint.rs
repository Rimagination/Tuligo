//! Decode colours in linear light. Normals from each projection are
//! converted to world-space slopes before blending and atlas conversion.
use super::*;
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::Arc;
type Tex = Arc<RgbaImage>;
#[derive(Default)]
pub(super) struct Library {
    images: HashMap<std::path::PathBuf, Tex>,
    pixels: usize,
}
impl Library {
    fn decode(&mut self, bytes: &[u8]) -> Result<Tex> {
        let reader = image::io::Reader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(error)?;
        let (w, h) = reader.into_dimensions().map_err(error)?;
        let n = w as usize * h as usize;
        if w == 0 || h == 0 || w > 8192 || h > 8192 || n > 33554432 || self.pixels + n > 100663296 {
            return Err("bake input image budget exceeded".into());
        }
        self.pixels += n;
        Ok(Arc::new(
            image::load_from_memory(bytes).map_err(error)?.into_rgba8(),
        ))
    }
    pub(super) fn get(&mut self, root: &Path, v: &Value) -> Result<Tex> {
        let path = root.join(v.as_str().ok_or("expected a local PNG/JPEG file")?);
        if let Some(t) = self.images.get(&path) {
            return Ok(t.clone());
        }
        if fs::metadata(&path).map_err(error)?.len() > 134217728 {
            return Err("image exceeds 128 MiB".into());
        }
        let tex = self.decode(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)?;
        self.images.insert(path, tex.clone());
        Ok(tex)
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    pub(super) base: Vec3,
    pub(super) rough: f32,
    pub(super) metal: f32,
    pub(super) slope: Vec3,
}
impl Sample {
    fn add(&mut self, b: Self, w: f32) {
        self.base += b.base * w;
        self.rough += b.rough * w;
        self.metal += b.metal * w;
        self.slope += b.slope * w;
    }
    fn mix(self, b: Self, t: f32) -> Self {
        let mut c = Self::default();
        c.add(self, 1. - t);
        c.add(b, t);
        c
    }
}
// At most one visible camera per axis. Sharpen only where projections
// disagree, using one continuous set of weights for all PBR channels.
#[derive(Default)]
struct Blend {
    samples: [Sample; 3],
    weight: [f32; 3],
    len: usize,
}
impl Blend {
    fn push(&mut self, s: Sample, w: f32) {
        if w > 0. {
            self.samples[self.len] = s;
            self.weight[self.len] = w;
            self.len += 1;
        }
    }
    fn finish(mut self, strength: f32) -> Option<Sample> {
        if self.len == 0 {
            return None;
        }
        if self.len == 1 {
            return Some(self.samples[0]);
        }
        let mut conflict = 0.0f32;
        let peak = self.weight.into_iter().fold(0.0f32, f32::max);
        for i in 0..self.len {
            for j in 0..i {
                let (a, b) = (self.samples[i], self.samples[j]);
                let delta = (a.base - b.base)
                    .abs()
                    .max_element()
                    .max((a.metal - b.metal).abs())
                    .max((a.rough - b.rough).abs())
                    .max(0.5 * (a.slope - b.slope).abs().max_element());
                // Negligible third views should not sharpen an otherwise agreeing pair.
                let confidence = (self.weight[i].min(self.weight[j]) * 10. / peak).min(1.);
                conflict = conflict.max(delta * confidence);
            }
        }
        let t = ((conflict - 0.04) / 0.24).clamp(0., 1.);
        let sharpen = strength * t * t * (3. - 2. * t);
        let mut sum = 0.;
        for w in &mut self.weight[..self.len] {
            let q = *w / peak;
            *w *= 1. - sharpen * (1. - q.powi(5));
            sum += *w;
        }
        let mut output = Sample::default();
        for i in 0..self.len {
            output.add(self.samples[i], self.weight[i] / sum);
        }
        Some(output)
    }
}
struct Tap {
    u: [u32; 2],
    v: [u32; 2],
    t: Vec2,
}
impl Tap {
    fn new(uv: Vec2, img: &RgbaImage, clamp: bool) -> Self {
        let (w, h) = img.dimensions();
        let a = if clamp {
            uv.clamp(Vec2::ZERO, Vec2::ONE)
        } else {
            uv - uv.floor()
        };
        let p = a * Vec2::new(w as f32, h as f32) - Vec2::splat(0.5);
        let q = p.floor();
        let pair = |x: f32, n: u32| {
            [x as i32, x as i32 + 1].map(|i| {
                if clamp {
                    i.clamp(0, n as i32 - 1) as u32
                } else {
                    i.rem_euclid(n as i32) as u32
                }
            })
        };
        Self {
            u: pair(q.x, w),
            v: pair(q.y, h),
            t: p - q,
        }
    }
    fn read(&self, img: &RgbaImage, srgb: bool) -> glam::Vec4 {
        let lut = linear_table();
        let tap = |x, y| {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            let value = |v: u8| {
                if srgb {
                    lut[v as usize]
                } else {
                    v as f32 / 255.
                }
            };
            glam::Vec4::new(value(r), value(g), value(b), a as f32 / 255.)
        };
        let row = |y| tap(self.u[0], y).lerp(tap(self.u[1], y), self.t.x);
        row(self.v[0]).lerp(row(self.v[1]), self.t.y)
    }
}
fn linear_table() -> &'static [f32; 256] {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let t = i as f32 / 255.;
            if t <= 0.04045 {
                t / 12.92
            } else {
                ((t + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}
#[derive(Default)]
struct Layer {
    color: Option<Tex>,
    mr: Option<Tex>,
    rough: Option<Tex>,
    metal: Option<Tex>,
    normal: Option<Tex>,
    mask: Option<Tex>,
    rough_value: Option<f32>,
    metal_value: Option<f32>,
    tint: Vec3,
    scale: f32,
    opacity: f32,
    clamp: [bool; 3],
    tile: Option<f32>,
    cylinder: Option<(Vec2, f32)>,
    embedded: bool,
    directx: bool,
}
impl Layer {
    fn parse(v: &Value, root: &Path, lib: &mut Library, view: bool) -> Result<Self> {
        fields(
            v,
            if view {
                &[
                    "basecolor",
                    "mr",
                    "roughness",
                    "metallic",
                    "normal",
                    "mask",
                    "opacity",
                    "normal_scale",
                    "normal_format",
                    "tint",
                ]
            } else {
                &[
                    "basecolor",
                    "mr",
                    "roughness",
                    "metallic",
                    "normal",
                    "tile_m",
                    "projection",
                    "normal_scale",
                    "normal_format",
                    "tint",
                ]
            },
        )?;
        let mut l = Self {
            scale: num(v, "normal_scale", 1., 0., 8.)?,
            opacity: num(v, "opacity", 1., 0., 1.)?,
            tint: Vec3::ONE,
            clamp: [view; 3],
            ..Self::default()
        };
        if let Some(value) = v.get("tint") {
            l.tint = Vec3::from_array(serde_json::from_value(value.clone()).map_err(error)?);
            if !l.tint.is_finite() || l.tint.min_element() < 0. || l.tint.max_element() > 8. {
                return Err("invalid linear tint".into());
            }
        }
        if !view {
            l.tile = Some(num(v, "tile_m", 1., 0.0001, 100000.)?);
        }
        l.directx = match v.get("normal_format").map(Value::as_str) {
            None | Some(Some("OpenGL")) => false,
            Some(Some("DirectX")) => true,
            _ => return Err("expected OpenGL or DirectX".into()),
        };
        for (key, dst) in [
            ("basecolor", &mut l.color),
            ("mr", &mut l.mr),
            ("normal", &mut l.normal),
            ("mask", &mut l.mask),
        ] {
            if let Some(x) = v.get(key) {
                *dst = Some(lib.get(root, x)?);
            }
        }
        for (key, dst, val) in [
            ("roughness", &mut l.rough, &mut l.rough_value),
            ("metallic", &mut l.metal, &mut l.metal_value),
        ] {
            if let Some(x) = v.get(key) {
                if x.is_number() {
                    *val = Some(num(v, key, 0., 0., 1.)?);
                } else {
                    *dst = Some(lib.get(root, x)?);
                }
            }
        }
        if !view && l.color.is_none() {
            return Err("a tiled material needs basecolor".into());
        }
        Ok(l)
    }
    fn sample(&self, uv: Vec2, axes: [Vec3; 2], mut s: Sample) -> (Sample, f32) {
        let read =
            |img: &Tex, index: usize| Tap::new(uv, img, self.clamp[index]).read(img, index == 0);
        let mut alpha = self.opacity;
        if let Some(tex) = &self.color {
            let c = read(tex, 0);
            alpha *= c.w;
            s.base = if self.embedded {
                s.base * c.truncate()
            } else {
                c.truncate()
            };
        }
        s.base *= self.tint;
        if let Some(tex) = &self.mr {
            let v = read(tex, 1);
            if self.embedded {
                s.rough *= v.y;
                s.metal *= v.z;
            } else {
                s.rough = v.y;
                s.metal = v.z;
            }
        }
        if let Some(tex) = &self.rough {
            s.rough = read(tex, 1).x;
        }
        if let Some(tex) = &self.metal {
            s.metal = read(tex, 1).x;
        }
        if let Some(v) = self.rough_value {
            s.rough = v;
        }
        if let Some(v) = self.metal_value {
            s.metal = v;
        }
        if let Some(tex) = &self.mask {
            alpha *= read(tex, 1).x;
        }
        if let Some(tex) = &self.normal {
            let v = read(tex, 2).truncate() * 2. - Vec3::ONE;
            let y = if self.directx { -v.y } else { v.y };
            s.slope = (axes[0] * v.x + axes[1] * y) * (self.scale / v.z.max(0.1));
        }
        (s, alpha)
    }

    fn project(&self, p: Vec3, weights: Vec3, tile: f32, deghost: f32, fallback: Sample) -> Sample {
        let axes = [[Vec3::Y, Vec3::Z], [Vec3::X, Vec3::Z], [Vec3::X, Vec3::Y]];
        let mut acc = Blend::default();
        for (axis, a) in axes.into_iter().enumerate() {
            if weights[axis] < 1e-9 {
                continue;
            }
            let q = Vec2::new(a[0].dot(p), a[1].dot(p)) / tile;
            acc.push(self.sample(q, a, fallback).0, weights[axis]);
        }
        acc.finish(deghost).unwrap_or(fallback)
    }
}

// Reuse the existing PBR map decoder. Only the linear luminance ratio
// modulates pigment, so a coloured scan can also dress a neutral fabric.
pub(super) struct Detail {
    layer: Layer,
    mean: f32,
    pub digest: String,
}
impl Detail {
    const LUMA: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
    pub fn load(spec: &Value, root: &Path, lib: &mut Library) -> Result<Self> {
        use sha2::{Digest, Sha256};
        fields(
            spec,
            &[
                "basecolor",
                "roughness",
                "normal",
                "normal_format",
                "normal_scale",
                "tile_m",
            ],
        )?;
        let layer = Layer::parse(spec, root, lib, false)?;
        let tex = layer.color.as_ref().unwrap();
        let linear = linear_table();
        let mut sum = 0_f64;
        for pixel in tex.pixels() {
            let [r, g, b, _] = pixel.0.map(|v| linear[v as usize]);
            sum += Self::LUMA.dot(Vec3::new(r, g, b)) as f64;
        }
        let mean = (sum / (tex.width() * tex.height()) as f64) as f32;
        if mean < 1e-5 {
            return Err("detail map needs nonblack samples".into());
        }
        let mut hash = Sha256::new();
        for map in [&layer.color, &layer.rough, &layer.normal]
            .into_iter()
            .flatten()
        {
            hash.update(map.width().to_le_bytes());
            hash.update(map.height().to_le_bytes());
            hash.update(map.as_raw());
        }
        Ok(Self {
            layer,
            mean,
            digest: format!("{:x}", hash.finalize()),
        })
    }
    pub fn modulate(&self, p: Vec3, n: Vec3, s: &mut Sample, mix: f32) {
        let seed = Sample {
            base: Vec3::ONE,
            rough: s.rough,
            metal: s.metal,
            slope: Vec3::ZERO,
        };
        let detail = self
            .layer
            .project(p, n.abs().powf(4.), self.layer.tile.unwrap(), 0.4, seed);
        let luma = detail.base.dot(Self::LUMA) / self.mean;
        s.base *= 1. + mix * (luma.clamp(0.18, 2.8) - 1.);
        s.rough += mix * (detail.rough - s.rough);
        s.slope += mix * detail.slope;
    }
}
pub(super) struct Paint {
    pub finishes: finish::Set,
    slots: Vec<Option<Layer>>,
    references: Vec<Option<Layer>>,
    power: f32,
    deghost: f32,
}
impl Paint {
    pub fn load(
        data: &[u8],
        materials: &[Material],
        root: &Path,
        cfg: &Value,
        tris: &[Tri],
    ) -> Result<Self> {
        let mut lib = Library::default();
        let mut slots = Vec::new();
        let buffer = geometry::Buffer::parse(data)?;
        let images = &buffer.doc["materials"];
        let inputs = &cfg["materials"];
        if let Some(x) = cfg.get("materials") {
            let names: Vec<_> = materials
                .iter()
                .filter(|m| m.selected)
                .map(|m| m.name.as_str())
                .collect();
            fields(x, &names)?;
        }
        for (id, m) in materials.iter().enumerate() {
            let spec = &images[id];
            let pbr = &spec["pbrMetallicRoughness"];
            if !m.selected {
                slots.push(None);
                continue;
            }
            if let Some(x) = inputs.get(&m.name) {
                let mut layer = Layer::parse(x, root, &mut lib, false)?;
                match x.get("projection").map(Value::as_str) {
                    None | Some(Some("triplanar")) => {}
                    Some(Some("cylinder_z")) => {
                        let mut lo = Vec2::splat(f32::INFINITY);
                        let mut hi = Vec2::splat(f32::NEG_INFINITY);
                        for p in tris.iter().filter(|t| t.mat == id).flat_map(|t| t.p) {
                            lo = lo.min(p.truncate());
                            hi = hi.max(p.truncate());
                        }
                        let radius = (hi - lo).element_sum() * 0.25;
                        if !radius.is_finite() || radius < 1e-7 {
                            return Err(format!("invalid cylinder bounds for {}", m.name));
                        }
                        let repeats = (std::f32::consts::TAU * radius / layer.tile.unwrap())
                            .round()
                            .max(1.);
                        layer.cylinder = Some(((lo + hi) * 0.5, repeats));
                    }
                    _ => return Err("projection must be triplanar or cylinder_z".into()),
                }
                slots.push(Some(layer));
            } else if pbr.get("baseColorTexture").is_some()
                || pbr.get("metallicRoughnessTexture").is_some()
                || spec.get("normalTexture").is_some()
            {
                if cfg.get("finish").is_some() && cfg.get("views").is_none() {
                    // Mark this slot as authored, but skip costly decoding when
                    // the original primitive and its textures will be retained.
                    slots.push(Some(Layer::default()));
                    continue;
                }
                if tris.iter().any(|t| t.mat == id && t.uv.is_none()) {
                    return Err(format!("{} lacks source UV0", m.name));
                }
                let src = crate::pbr::embedded_sources(&m.name, &buffer.doc, buffer.bytes)?;
                let mut layer = Layer {
                    embedded: true,
                    tint: Vec3::ONE,
                    opacity: 1.,
                    scale: spec["normalTexture"]["scale"].as_f64().unwrap_or(1.) as f32,
                    ..Layer::default()
                };
                for (i, img) in src.into_iter().enumerate() {
                    if let Some(tex) = img {
                        layer.clamp[i] = tex.clamp;
                        let decoded = lib.decode(tex.bytes)?;
                        match i {
                            0 => layer.color = Some(decoded),
                            1 => layer.mr = Some(decoded),
                            _ => layer.normal = Some(decoded),
                        }
                    }
                }
                slots.push(Some(layer));
            } else {
                slots.push(None);
            }
        }
        if let Some(x) = cfg.get("views") {
            fields(x, &views::NAMES)?;
        }
        let references = views::NAMES
            .iter()
            .map(|k| {
                cfg["views"]
                    .get(k)
                    .map(|v| Layer::parse(v, root, &mut lib, true))
                    .transpose()
            })
            .collect::<Result<_>>()?;
        let finishes = finish::Set::load(cfg, materials, tris, root, &mut lib, |id| {
            slots[id].is_some()
        })?;
        Ok(Self {
            finishes,
            slots,
            references,
            power: num(cfg, "power", 4., 1., 16.)?,
            deghost: num(cfg, "deghost", 1., 0., 1.)?,
        })
    }

    pub fn shade(
        &self,
        id: usize,
        t: &Tri,
        mat: &Material,
        b: Vec3,
        uv: [Vec2; 3],
        views: &[views::View],
    ) -> Pixel {
        let p = interp(t.p, b);
        let face = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
        let n = interp(t.n, b).normalize_or(face);
        let mut directions = 0u8;
        let mut weights = Vec3::ZERO;
        for (k, v) in views.iter().enumerate() {
            let cos = n.dot(v.dir);
            if cos > 0.001 && v.visible(v.project(p), p, face, id) {
                directions |= 1 << k;
                weights += v.dir.abs() * cos.powf(self.power);
            }
        }
        let mut base = Sample {
            base: mat.color,
            rough: mat.rough,
            metal: mat.metal,
            slope: Vec3::ZERO,
        };
        if let Some(l) = &self.slots[t.mat] {
            if let Some((center, repeats)) = l.cylinder {
                // A whole number of repeats closes the wrap at the atan2 branch.
                let radial = (p.truncate() - center).normalize_or(Vec2::X);
                let u = radial.y.atan2(radial.x) * repeats / std::f32::consts::TAU;
                let tangent = Vec3::new(-radial.y, radial.x, 0.);
                base = l
                    .sample(
                        Vec2::new(u, p.z / l.tile.unwrap()),
                        [tangent, Vec3::Z],
                        Sample {
                            base: Vec3::ONE,
                            rough: 0.5,
                            ..Sample::default()
                        },
                    )
                    .0;
            } else if let Some(tile) = l.tile {
                // The tiled source is a material, never a photograph: it can
                // safely cover unseen recesses. Use identical world axes to
                // Waterframe's dominant-axis projection on flat faces.
                let w = if weights.element_sum() > 1e-6 {
                    weights
                } else {
                    n.abs().powf(self.power)
                };
                base = l.project(
                    p,
                    w,
                    tile,
                    self.deghost,
                    Sample {
                        base: Vec3::ONE,
                        rough: 0.5,
                        ..Sample::default()
                    },
                );
            } else if let Some(old) = t.uv {
                base = l
                    .sample(
                        old[0] * b.x + old[1] * b.y + old[2] * b.z,
                        frame(t.p, old, n),
                        base,
                    )
                    .0;
            }
        }
        if let Some(surface) = &self.finishes.layers[t.mat] {
            base = self
                .finishes
                .shade(surface, t.group, p, n, directions & (1 << 4) != 0);
        }
        let mut refs = Blend::default();
        let mut opacity = 0.;
        for (k, v) in views.iter().enumerate() {
            let cos = n.dot(v.dir);
            if directions & (1 << k) == 0 {
                continue;
            }
            let q = v.project(p);
            if let Some(layer) = &self.references[k] {
                let (s, alpha) = layer.sample(q, [v.right, v.down], base);
                let w = cos.powf(self.power);
                refs.push(s, w * alpha);
                opacity = alpha.max(opacity);
            }
        }
        let edited = refs.len > 0;
        if let Some(normalized) = refs.finish(self.deghost) {
            base = base.mix(normalized, opacity);
        }
        let [a, c] = frame(t.p, uv, n);
        let normal = Vec3::new(base.slope.dot(a), base.slope.dot(c), 1.).normalize_or(Vec3::Z);
        let srgb = |t: f32| {
            byte(if t <= 0.0031308 {
                t * 12.92
            } else {
                1.055 * t.powf(1. / 2.4) - 0.055
            })
        };
        Pixel {
            color: base.base.to_array().map(srgb),
            mr: [255, byte(base.rough), byte(base.metal)],
            normal: normal.to_array().map(|x| byte(0.5 * x + 0.5)),
            dirs: directions,
            edited,
        }
    }
}
fn byte(v: f32) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}
fn frame(p: [Vec3; 3], uv: [Vec2; 3], n: Vec3) -> [Vec3; 2] {
    let (a, b) = (uv[1] - uv[0], uv[2] - uv[0]);
    let (e, f) = (p[1] - p[0], p[2] - p[0]);
    let sign = a.perp_dot(b).signum();
    let u = (e * b.y - f * a.y) * sign;
    let v = (f * a.x - e * b.x) * sign;
    let x = (u - n * n.dot(u)).normalize_or_zero();
    let y = n.cross(x);
    [x, y * y.dot(v).signum()]
}
#[test]
fn mirrored_uv_reverses_one_tangent() {
    let [x, y] = frame(
        [Vec3::ZERO, Vec3::X, Vec3::Y],
        [Vec2::ZERO, Vec2::NEG_X, Vec2::Y],
        Vec3::Z,
    );
    assert_eq!(x, Vec3::NEG_X);
    assert_eq!(y, Vec3::Y);
}
#[test]
fn discordant_details_sharpen_without_hard_switches() {
    let mix = |strength, second, col| {
        let mut b = Blend::default();
        b.push(Sample::default(), 1.);
        b.push(
            Sample {
                base: Vec3::splat(col),
                rough: col,
                metal: col,
                slope: Vec3::X * col,
            },
            second,
        );
        b.finish(strength).unwrap()
    };
    let legacy = mix(0., 0.5, 1.);
    assert!((legacy.metal - 1. / 3.).abs() < 1e-6);
    let sharp = mix(1., 0.5, 1.);
    assert!(sharp.metal < 0.02);
    assert_eq!(sharp.rough, sharp.base.x);
    assert_eq!(sharp.slope.x, sharp.metal);
    assert_eq!(mix(1., 1., 1.).metal, 0.5);
    assert_eq!(mix(1., 0.5, 0.02).metal, mix(0., 0.5, 0.02).metal);
}
