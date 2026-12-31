//! Calibrate diffuse sRGB quantiles on covered texels, before seam padding.
//! This is a bounded affine fit, not an estimate of the light or a BRDF.
use super::*;

pub(super) struct Histogram {
    bins: Box<[[u32; 256]; 3]>,
    count: u32,
}
type Table = Box<[[u8; 256]; 3]>;
const LEVELS: [f32; 7] = [0.05, 0.15, 0.30, 0.5, 0.70, 0.85, 0.95];
impl Histogram {
    pub fn new() -> Self {
        Self {
            bins: Box::new([[0; 256]; 3]),
            count: 0,
        }
    }
    pub fn add(&mut self, rgb: [u8; 3]) {
        for (row, c) in self.bins.iter_mut().zip(rgb) {
            row[c as usize] += 1;
        }
        self.count += 1;
    }
    pub fn reference(img: &image::RgbaImage, region: Option<&Value>) -> Result<Self> {
        let [x, y, w, h] = match region {
            Some(r) => serde_json::from_value(r.clone())
                .map_err(|_| "expected region [x,y,width,height] in pixels")?,
            None => [0, 0, img.width(), img.height()],
        };
        if w == 0
            || h == 0
            || w > img.width()
            || h > img.height()
            || x > img.width() - w
            || y > img.height() - h
        {
            return Err("swatch region outside reference image".into());
        }
        let mut hist = Self::new();
        for j in y..y + h {
            for i in x..x + w {
                let [r, g, b, a] = img.get_pixel(i, j).0;
                if a >= 128 {
                    hist.add([r, g, b]);
                }
            }
        }
        if hist.count < 16 {
            return Err("swatch needs at least 16 opaque pixels".into());
        }
        Ok(hist)
    }
    fn quantiles(&self, c: usize) -> [f32; 7] {
        let mut sum = 0;
        let mut i = 0;
        LEVELS.map(|q| {
            let rank = ((self.count - 1) as f32 * q).round() as u32;
            while i < 255 && sum + self.bins[c][i] <= rank {
                sum += self.bins[c][i];
                i += 1;
            }
            i as f32
        })
    }
    pub fn fit(&self, other: &Self) -> Result<(Table, Value)> {
        if self.count < 16 {
            return Err("swatch fit needs at least 16 covered texels, increase atlas size".into());
        }
        let mut lut = Box::new([[0; 256]; 3]);
        let mut before = 0.;
        let mut after = 0.;
        for c in 0..3 {
            let x = self.quantiles(c);
            let y = other.quantiles(c);
            let mx = x.iter().sum::<f32>() / 7.;
            let my = y.iter().sum::<f32>() / 7.;
            let mut var = 0.;
            let mut cov = 0.;
            for i in 0..7 {
                var += (x[i] - mx).powi(2);
                cov += (x[i] - mx) * (y[i] - my);
            }
            let gain = if var < 1. {
                1.
            } else {
                (cov / var).clamp(0.35, 3.)
            };
            let error = |v: &[u8; 256]| {
                (0..7)
                    .map(|i| (v[x[i] as usize] as f32 - y[i]).powi(2))
                    .sum::<f32>()
            };
            let identity = std::array::from_fn(|i| i as u8);
            let fitted = std::array::from_fn(|i| {
                ((i as f32 - mx) * gain + my).round().clamp(0., 255.) as u8
            });
            lut[c] = if error(&fitted) < error(&identity) {
                fitted
            } else {
                identity
            };
            before += error(&identity);
            after += error(&lut[c]);
        }
        Ok((
            lut,
            json!({"reference_pixels":other.count,"covered_texels":self.count,
            "quantile_rmse_before":(before/21.).sqrt(),"quantile_rmse_after":(after/21.).sqrt()}),
        ))
    }
}
