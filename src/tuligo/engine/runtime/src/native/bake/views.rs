//! Fixed orthographic cameras. Texel centres, visibility queries and
//! exported view maps all use the same right/down projection convention.
use super::*;
use image::{ImageBuffer, Luma, Rgba};

pub(super) const NAMES: [&str; 6] = ["front", "back", "left", "right", "top", "bottom"];
// Viewer direction from surface, horizontal image axis, vertical image axis.
const AXES: [(Vec3, Vec3, Vec3); 6] = [
    (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z),
    (Vec3::Y, Vec3::NEG_X, Vec3::NEG_Z),
    (Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z),
    (Vec3::X, Vec3::Y, Vec3::NEG_Z),
    (Vec3::Z, Vec3::X, Vec3::NEG_Y),
    (Vec3::NEG_Z, Vec3::X, Vec3::Y),
];
pub(super) struct View {
    pub dir: Vec3,
    pub right: Vec3,
    pub down: Vec3,
    center: Vec3,
    pub span: f32,
    size: usize,
    depths: Vec<f32>,
    ids: Vec<u32>,
}
impl View {
    pub fn project(&self, p: Vec3) -> Vec2 {
        let q = (p - self.center) / self.span;
        Vec2::new(q.dot(self.right), q.dot(self.down)) + Vec2::splat(0.5)
    }
    fn depth(&self, p: Vec3) -> f32 {
        (p - self.center).dot(self.dir)
    }
    // Evaluate the plane at the *sampled pixel centre*, not the query
    // position. Otherwise steeply sloping surfaces incorrectly self-occlude.
    pub fn visible(&self, uv: Vec2, p: Vec3, face: Vec3, id: usize) -> bool {
        let a = uv * self.size as f32;
        let x = a.x as usize;
        let y = a.y as usize;
        if x >= self.size || y >= self.size || uv.min_element() < 0. {
            return false;
        }
        let i = y * self.size + x;
        if self.ids[i] == id as u32 {
            return true;
        }
        if self.ids[i] == u32::MAX {
            return false;
        }
        let dt = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a) * (self.span / self.size as f32);
        let den = face.dot(self.dir);
        let offset = if den.abs() > 0.05 {
            -(dt.x * face.dot(self.right) + dt.y * face.dot(self.down)) / den
        } else {
            0.
        };
        let step = self.span / self.size as f32;
        let z = self.depth(p) + offset.clamp(-step * 2., step * 2.);
        (self.depths[i] - z).abs() <= 0.65 * step
    }
    pub fn info(&self, name: &str) -> Value {
        json!({"name":name,"direction":self.dir.to_array(),"right":self.right.to_array(),"down":self.down.to_array(),
            "center_m":self.center.to_array(),"span_m":self.span,"size":self.size,
            "covered":self.ids.iter().filter(|&&v|v!=u32::MAX).count()})
    }
}
pub(super) fn build(tris: &[Tri], size: usize) -> Result<Vec<View>> {
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for t in tris {
        for p in t.p {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    let center = (lo + hi) * 0.5;
    let span = (hi - lo).max_element() * 1.04;
    if span < 1e-7 || !span.is_finite() || !center.is_finite() {
        return Err("invalid projection bounds".into());
    }
    Ok(AXES
        .into_par_iter()
        .map(|(dir, right, down)| {
            let mut v = View {
                dir,
                right,
                down,
                center,
                span,
                size,
                depths: vec![f32::NEG_INFINITY; size * size],
                ids: vec![u32::MAX; size * size],
            };
            for (i, t) in tris.iter().enumerate() {
                let screen = t.p.map(|p| v.project(p) * size as f32);
                let depths = Vec3::from_array(t.p.map(|p| v.depth(p)));
                raster(screen, size, |j, b| {
                    let z = b.dot(depths);
                    if z > v.depths[j] {
                        v.depths[j] = z;
                        v.ids[j] = i as u32;
                    }
                });
            }
            v
        })
        .collect())
}

pub(super) fn export(root: &Path, views: &[View], tris: &[Tri]) -> Result<()> {
    fs::create_dir(root).map_err(error)?;
    views
        .par_iter()
        .enumerate()
        .try_for_each(|(k, v)| -> Result<()> {
            let name = NAMES[k];
            let n = v.size as u32;
            let mut depth = ImageBuffer::<Luma<u16>, Vec<u16>>::new(n, n);
            let mut normals = ImageBuffer::<Rgba<u16>, Vec<u16>>::new(n, n);
            let mut positions = normals.clone();
            for (j, &id) in v.ids.iter().enumerate() {
                if id == u32::MAX {
                    continue;
                }
                let t = &tris[id as usize];
                let (x, y) = ((j % v.size) as u32, (j / v.size) as u32);
                let q = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / n as f32 - Vec2::splat(0.5))
                    * v.span;
                let p = v.right * q.x + v.down * q.y + v.dir * v.depths[j];
                let uv = t.p.map(|p| v.project(p) * n as f32);
                let b = bary(uv, Vec2::new(x as f32 + 0.5, y as f32 + 0.5)).unwrap_or(Vec3::X);
                let normal = interp(t.n, b).normalize_or_zero();
                let enc = |x: f32| (x.clamp(0., 1.) * 65535.).round() as u16;
                let rgba = |v: Vec3| Rgba([enc(v.x), enc(v.y), enc(v.z), 65535]);
                normals.put_pixel(x, y, rgba(normal * 0.5 + Vec3::splat(0.5)));
                positions.put_pixel(x, y, rgba(p / v.span + Vec3::splat(0.5)));
                depth.put_pixel(x, y, Luma([enc(0.5 - v.depths[j] / v.span)]));
            }
            depth
                .save(root.join(format!("{name}-depth.png")))
                .map_err(error)?;
            normals
                .save(root.join(format!("{name}-normal.png")))
                .map_err(error)?;
            positions
                .save(root.join(format!("{name}-position.png")))
                .map_err(error)?;
            Ok(())
        })?;
    save_json(
        &root.join("cameras.json"),
        &json!({"axes":"Z-up, metres","position":"center_m + (rgb - 0.5) * span_m","normal":"2 * rgb - 1","depth":"distance from near plane / span_m, 0 = empty","views":info(views)}),
    )
}
pub(super) fn info(views: &[View]) -> Vec<Value> {
    views.iter().zip(NAMES).map(|(v, n)| v.info(n)).collect()
}
