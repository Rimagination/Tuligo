//! Directional tree shadows in light space. Ground UVs and projected geometry
//! use the same shear, so slopes, road lifts and tile borders all line up.
use super::*;
use glam::{Quat, Vec2, Vec3};
use image::{GrayImage, Luma};
use std::sync::OnceLock;

struct Caster {
    digest: [u8; 32],
    origin: P,
    radius: f64,
    rotation: Quat,
    scale: Vec3,
    model: usize,
}
pub(super) struct Sun {
    slope: P,
    trees: Vec<Caster>,
    reach: f64,
}
pub(super) struct Region<'a> {
    slope: P,
    trees: Vec<&'a Caster>,
    lo: P,
    hi: P,
}
pub(super) struct Map {
    slope: P,
    origin: P,
    extent: P,
    pub png: Vec<u8>,
}
fn project(v: V, slope: P) -> P {
    v.truncate() - v.z * slope
}

impl Sun {
    pub fn new(direction: [f64; 3], jobs: &[Job], frame: &Frame, dem: &Dem) -> Result<Self> {
        let d = V::from_array(direction);
        let slope = d.truncate() / d.z;
        if d.z <= 0. || !slope.is_finite() || slope.length() > 5. {
            return Err(
                "tree_sun_enu needs a sun direction at least 11.31 degrees above the horizon"
                    .into(),
            );
        }
        let mut trees = Vec::new();
        let mut reach = 0f64;
        for j in jobs.iter().filter(|j| j.detail == 0) {
            let mut grid = None;
            for tree in &j.items {
                let Kind::Tree(h) = tree.kind else { continue };
                let g = grid.get_or_insert_with(|| Grid::new(frame, dem, j.lo, j.hi, j.n));
                let p = tree.center();
                let origin = project(frame.enu(p, g.height(p)), slope);
                let (q, s) = trees::transform(tree, h as f32);
                let radius = 1.2 * s[0] as f64 + h * slope.length() + 1.;
                reach = reach.max(radius);
                trees.push(Caster {
                    digest: tree.digest,
                    origin,
                    radius,
                    rotation: Quat::from_array(q),
                    scale: Vec3::from_array(s),
                    model: trees::model(tree),
                });
            }
        }
        trees.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
        Ok(Self {
            slope,
            trees,
            reach,
        })
    }
    // A branch can overhang a neighboring tile. Include those trees in its cache key.
    pub fn region(&self, g: &Grid, f: &Frame, hash: &mut Sha256) -> Option<Region<'_>> {
        let mut lo = P::splat(f64::INFINITY);
        let mut hi = -lo;
        for j in 0..=g.n {
            for i in 0..=g.n {
                let p = g.point(i, j);
                let q = project(f.enu(p.truncate(), p.z), self.slope);
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        lo -= P::splat(1.5);
        hi += P::splat(1.5);
        let start = self
            .trees
            .partition_point(|c| c.origin.x < lo.x - self.reach);
        let mut trees = Vec::new();
        let mut lower = P::splat(f64::INFINITY);
        let mut upper = -lower;
        for c in self.trees[start..]
            .iter()
            .take_while(|c| c.origin.x <= hi.x + self.reach)
        {
            let r = P::splat(c.radius);
            if (c.origin + r).cmplt(lo).any() || (c.origin - r).cmpgt(hi).any() {
                continue;
            }
            lower = lower.min(c.origin - r);
            upper = upper.max(c.origin + r);
            trees.push(c);
        }
        if trees.is_empty() {
            return None;
        }
        hash.update(b"tree-shadow-v2");
        hash.update(bytemuck::bytes_of(&self.slope.to_array()));
        for c in &trees {
            hash.update(c.digest);
            hash.update(bytemuck::bytes_of(&c.origin.to_array()));
        }
        Some(Region {
            slope: self.slope,
            trees,
            lo: lo.max(lower),
            hi: hi.min(upper),
        })
    }
}

impl Region<'_> {
    pub fn bake(&self) -> Result<Map> {
        // Snap the light-space grid to avoid seams. Limit texture memory on large exports.
        let ratio = (2040. / (self.hi - self.lo).max_element()).min(6.);
        let origin = (self.lo * ratio).floor() - 3.;
        let size = (self.hi * ratio - origin + 3.).ceil().as_uvec2();
        let mut im = GrayImage::from_pixel(size.x, size.y, Luma([255]));
        for c in &self.trees {
            let base = ((c.origin * ratio - origin) - 0.5).as_vec2();
            let project = |p: Vec3| {
                let v = c.rotation * (p * c.scale);
                base + (Vec2::new(v.x, -v.z) - self.slope.as_vec2() * v.y) * ratio as f32
            };
            let atlas = &alphas()[c.model];
            for (k, card) in crown::layout(c.model, 0).iter().enumerate() {
                let a = project(card.origin);
                let u = project(card.origin + card.right) - a;
                let v = project(card.origin + card.down) - a;
                let x = k as u32 % 4 * 320;
                let y = k as u32 / 4 * 320;
                raster(&mut im, a, u, v, false, |s, t, old| {
                    let alpha = atlas.get_pixel(x + (s * 320.) as u32, y + (t * 320.) as u32)[0];
                    old.min(old.saturating_sub((alpha as u16 * 70 / 255) as u8).max(155))
                });
            }
            for tri in trees::stem_points(c.model).chunks_exact(3) {
                let [a, b, d] = [0, 1, 2].map(|i| project(tri[i]));
                raster(&mut im, a, b - a, d - a, true, |_, _, _| 140);
            }
        }
        // Narrow penumbra. Ignore clear areas so empty city blocks stay cheap.
        let width = im.width() as usize;
        let mut soft = im.clone();
        for (i, &v) in im.as_raw().iter().enumerate() {
            if v == 255
                || i < width + 1
                || i + width + 1 >= im.as_raw().len()
                || i % width == 0
                || i % width == width - 1
            {
                continue;
            }
            let amount = 255 - v;
            for (j, weight) in [
                (i - width - 1, 1),
                (i - width, 2),
                (i - width + 1, 1),
                (i - 1, 2),
                (i, 4),
                (i + 1, 2),
                (i + width - 1, 1),
                (i + width, 2),
                (i + width + 1, 1),
            ] {
                let pixel = &mut soft.as_mut()[j];
                if j == i {
                    *pixel = pixel.saturating_add((amount as u16 * 3 / 4) as u8);
                } else {
                    *pixel = pixel.saturating_sub(((amount as u16 * weight + 8) / 16) as u8);
                }
            }
        }
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Default,
            image::codecs::png::FilterType::NoFilter,
        );
        soft.write_with_encoder(encoder).map_err(error)?;
        Ok(Map {
            slope: self.slope,
            origin: origin / ratio,
            extent: size.as_dvec2() / ratio,
            png,
        })
    }
}
impl Map {
    pub fn uv(&self, [x, y, z]: [f32; 3]) -> [f32; 2] {
        let p = project(V::new(x as f64, -z as f64, y as f64), self.slope);
        ((p - self.origin) / self.extent).as_vec2().to_array()
    }
}
fn alphas() -> &'static [GrayImage; 2] {
    static DATA: OnceLock<[GrayImage; 2]> = OnceLock::new();
    DATA.get_or_init(|| {
        trees::PNG.map(|levels| {
            let im = image::load_from_memory(levels[0]).unwrap().into_rgba8();
            GrayImage::from_fn(im.width(), im.height(), |x, y| {
                Luma([im.get_pixel(x, y)[3]])
            })
        })
    })
}

fn raster(
    im: &mut GrayImage,
    a: Vec2,
    u: Vec2,
    v: Vec2,
    triangle: bool,
    shade: impl Fn(f32, f32, u8) -> u8,
) {
    let det = u.perp_dot(v);
    if det.abs() < 1e-6 {
        return;
    }
    let lo = (a + u.min(Vec2::ZERO) + v.min(Vec2::ZERO))
        .ceil()
        .max(Vec2::ZERO)
        .as_ivec2();
    let hi = (a + u.max(Vec2::ZERO) + v.max(Vec2::ZERO))
        .floor()
        .min(Vec2::new(im.width() as f32 - 1., im.height() as f32 - 1.))
        .as_ivec2();
    for y in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            let d = Vec2::new(x as f32, y as f32) - a;
            let s = d.perp_dot(v) / det;
            let t = u.perp_dot(d) / det;
            if (0.0..1.).contains(&s) && (0.0..1.).contains(&t) && (!triangle || s + t <= 1.) {
                let pixel = &mut im.get_pixel_mut(x as u32, y as u32)[0];
                *pixel = shade(s, t, *pixel);
            }
        }
    }
}
