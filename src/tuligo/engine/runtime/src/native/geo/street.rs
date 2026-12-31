//! Shared metre-scale surface sheets, generated once per district.
use super::*;
use image::{GrayImage, ImageOutputFormat, Rgb, RgbImage};
use std::io::Cursor;

pub(super) const FILES: [&str; 2] = ["concrete_wall_004.jpg", "clean_asphalt.jpg"];
pub(super) const VERSION: &str = "street-materials-v1";
pub(super) struct Library {
    pub digest: String,
    pub axis: P,
    pub concrete: GrayImage,
    maps: [[Vec<u8>; 3]; 2],
}

// Four times the heading folds the two perpendicular street directions together.
// Weight by segment length, not by the number of nodes on a way.
fn grid_axis(features: &[Feature]) -> P {
    let mut sum = P::ZERO;
    let mut total = 0.;
    for road in features
        .iter()
        .filter(|f| matches!(f.kind, Kind::Road(_, false)))
    {
        for pair in road.rings.iter().flat_map(|r| r.windows(2)) {
            let d = pair[1] - pair[0];
            sum += P::from_angle(4. * d.y.atan2(d.x)) * d.length();
            total += d.length();
        }
    }
    if sum.length() < 0.2 * total || total == 0. {
        P::X
    } else {
        P::from_angle(sum.y.atan2(sum.x) * 0.25)
    }
}

pub(super) fn normal(dx: f32, dy: f32) -> Rgb<u8> {
    let n = glam::Vec3::new(-dx, dy, 1.).normalize();
    Rgb(n.to_array().map(|c| ((c + 1.) * 127.5).round() as u8))
}

fn ground(src: &GrayImage, road: bool) -> Result<[Vec<u8>; 3]> {
    const N: u32 = 512;
    let pixels = image::imageops::resize(src, N, N, image::imageops::FilterType::Triangle);
    let mean = pixels.as_raw().iter().map(|&v| v as u32).sum::<u32>() as f32 / (N * N) as f32;
    let detail = |x, y| (pixels.get_pixel(x, y)[0] as f32 - mean).clamp(-72., 72.);
    let joint = |i: u32| {
        let t = i % (N / 4);
        match t.min(N / 4 - t) {
            0 => 1.,
            1 => 0.46,
            2..=4 => 0.14,
            _ => 0.,
        }
    };
    let height = |x, y| {
        let v = detail(x, y);
        if road {
            v * 0.0034
        } else {
            v * 0.0018 - 0.16 * f32::max(joint(x), joint(y))
        }
    };
    let base = RgbImage::from_fn(N, N, |x, y| {
        let v = detail(x, y);
        let (tone, rgb) = if road {
            (1.55 * v, [69., 70., 72.])
        } else {
            let slab = ((x / 128 * 7 + y / 128 * 11) % 13) as f32 - 6.;
            (
                v * 0.85 + slab - 70. * joint(x).max(joint(y)),
                [171., 167., 158.],
            )
        };
        Rgb(rgb.map(|c| (c + tone).clamp(2., 255.) as u8))
    });
    let rough = RgbImage::from_fn(N / 2, N / 2, |x, y| {
        let v = detail(2 * x, 2 * y);
        let value = if road {
            189. - 0.85 * v
        } else {
            204. - 0.53 * v
        };
        Rgb([255, (value.clamp(108., 244.) as u8 / 6) * 6, 0])
    });
    let bumps = RgbImage::from_fn(N, N, |x, y| {
        normal(
            height((x + 1) % N, y) - height((x + N - 1) % N, y),
            height(x, (y + 1) % N) - height(x, (y + N - 1) % N),
        )
    });
    Ok([
        atlas::encode(&base, ImageOutputFormat::Jpeg(92))?,
        atlas::encode(&rough, ImageOutputFormat::Png)?,
        atlas::encode(&bumps, ImageOutputFormat::Jpeg(91))?,
    ])
}

impl Library {
    pub fn load(dir: &Path, features: &[Feature]) -> Result<Self> {
        let axis = grid_axis(features);
        let mut digest = Sha256::new();
        digest.update(VERSION);
        digest.update(axis.x.to_le_bytes());
        digest.update(axis.y.to_le_bytes());
        let mut read = |name: &str| -> Result<GrayImage> {
            let path = dir.join(name);
            let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            digest.update(Sha256::digest(&data));
            let fmt = image::ImageFormat::Jpeg;
            let reader = image::io::Reader::with_format(Cursor::new(&data), fmt);
            if reader.into_dimensions().map_err(error)? != (1024, 1024) {
                return Err(format!("Expected 1024x1024 JPEG for {name}"));
            }
            Ok(image::load_from_memory_with_format(&data, fmt)
                .map_err(error)?
                .into_luma8())
        };
        let concrete = read(FILES[0])?;
        let asphalt = read(FILES[1])?;
        let (slabs, road) = rayon::join(|| ground(&concrete, false), || ground(&asphalt, true));
        Ok(Self {
            axis,
            concrete,
            digest: format!("{:x}", digest.finalize()),
            maps: [slabs?, road?],
        })
    }
    pub fn uv(&self, [x, _, z]: [f32; 3], mat: usize) -> [f32; 2] {
        let p = P::new(x as f64, -z as f64);
        let size = if mat == ROAD { 5.2 } else { 6. };
        [
            (p.dot(self.axis) / size) as f32,
            (-p.dot(self.axis.perp()) / size) as f32,
        ]
    }
    pub fn data(&self, mat: usize, channel: usize) -> &[u8] {
        &self.maps[usize::from(mat == ROAD)][channel]
    }
    pub fn filename(mat: usize, channel: usize) -> String {
        format!(
            "street-{mat}-{}",
            ["base.jpg", "mr.png", "normal.jpg"][channel]
        )
    }
    pub fn save_shared(&self, output: &Path) -> Result<usize> {
        let mut bytes = 0;
        for mat in [0, ROAD] {
            for channel in 0..3 {
                let data = self.data(mat, channel);
                save(output.join(Self::filename(mat, channel)), data)?;
                bytes += data.len();
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_axes_and_ground_projection() {
        let direction = P::from_angle(-0.47);
        let road = |d: P| Feature {
            id: 1,
            kind: Kind::Road(8., false),
            rings: vec![vec![P::ZERO, d * 10.]],
            lo: P::splat(-10.),
            hi: P::splat(10.),
            digest: [0; 32],
        };
        let axis = grid_axis(&[road(direction), road(-direction), road(direction.perp())]);
        assert!(axis.distance(direction) < 1e-8);
        let lib = Library {
            axis,
            concrete: GrayImage::new(1, 1),
            digest: String::new(),
            maps: Default::default(),
        };
        assert_eq!(lib.uv([2., 1., -3.], 0), lib.uv([2., 1.105, -3.], PATH));
        let [u, v] = lib.uv([axis.x as f32 * 6., 0., -axis.y as f32 * 6.], 0);
        assert!((u - 1.).abs() < 1e-6 && v.abs() < 1e-6);
    }
}
