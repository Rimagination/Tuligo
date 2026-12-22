//! Guided radiance cleanup, aerial perspective and output colour. All CPU work is parallel Rust.
use crate::settings::*;
use glam::{vec3, Vec3};
use image::{ImageBuffer, Rgb};
use rayon::prelude::*;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    time::{Duration, Instant},
};
pub type Layers = (Vec<Vec3>, Vec<f32>, Vec<Vec3>, Vec<Vec3>);
fn luma(c: Vec3) -> f32 {
    c.dot(vec3(0.25, 0.65, 0.1))
}
fn curve(x: Vec3) -> Vec3 {
    (x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14)).clamp(Vec3::ZERO, Vec3::ONE)
}
fn z(a: f32) -> f32 {
    let v = 10. * a;
    if v <= 0.01 || v > 9600. {
        20000.
    } else {
        v
    }
}
// This image exists only inside one proof session. No disk cache, no display transform.
pub struct Linear {
    pixels: Vec<Vec3>,
    depth: Vec<f32>,
}
pub fn from_cuda(pixels: Vec<Vec3>, mut depth: Vec<f32>) -> Linear {
    assert_eq!(pixels.len(), depth.len());
    depth.par_iter_mut().for_each(|d| *d = z(*d));
    Linear { pixels, depth }
}
// The sole field registry also defines the only knobs available to finish().
// Unknown fields stay in the trace input. Scene code never receives post values.
macro_rules! post_controls {
    ($($key:ident : $default:expr),+ $(,)?) => {
        #[derive(Clone,Debug,PartialEq)]
        pub struct Post {$( $key: f32, )+}
        pub const KEYS: &[&str] = &[$(stringify!($key)),+];
        pub fn split(mut art: serde_json::Value) -> (serde_json::Value, Post) {
            let obj=art.as_object_mut().expect("art must be a JSON object");
            let post=Post{$($key:obj.remove(stringify!($key)).and_then(|v|v.as_f64())
                .map(|v|v as f32).unwrap_or($default),)+};
            (art,post)
        }
    };
}
post_controls! {
    exposure:1.14, bloom:0.12, haze:0.00061, contrast:1., saturation:1.,
    shoulder:0., glare:0.8, sky:1., scatter:1., far_mist:0., air:0., output_width:0., optics:0.,sky_radiance:0.,
}
pub fn fits(w: u32, h: u32, mib: u64) -> bool {
    let stride = std::mem::size_of::<Vec3>() + std::mem::size_of::<f32>();
    u64::from(w) * u64::from(h) <= mib.saturating_mul(1 << 20) / stride as u64
}
#[test]
fn only_post_keys_leave_the_trace_unchanged() {
    use serde_json::json;
    let base = json!({"direct":2,"pbr":{"rc":{"gain":1}}});
    let (_, defaults) = split(base.clone());
    for k in KEYS {
        let mut edit = base.clone();
        edit[*k] = json!(2.99);
        let (trace, post) = split(edit);
        assert_eq!(trace, base);
        assert_ne!(post, defaults);
    }
    for k in [
        "direct",
        "wave",
        "new_field",
        "grain",
        "materials",
        "canopy",
        "pbr",
    ] {
        let mut edit = base.clone();
        edit[k] = json!(99);
        assert_ne!(split(edit).0, base);
    }
    assert!(fits(5760, 3240, 285));
    assert!(!fits(5760, 3240, 284));
    assert!(!fits(64, 64, 0));
}

// Same radiance samples, depth mapping, lens and tonemapping as the final
// frame. Only export this extra pass for a requested denoising comparison.
pub fn unfiltered(w: usize, h: usize, passes: &Layers, name: &str, post: &Post) {
    let frame = Linear {
        pixels: passes
            .0
            .iter()
            .map(|p| p.max(Vec3::ZERO).min(Vec3::splat(70.)))
            .collect(),
        depth: passes.1.iter().map(|&d| z(d)).collect(),
    };
    finish(w, h, &frame, &format!("{name}-unfiltered"), post);
}
// Branch before cleanup. Both outputs use identical paths, depth, exposure, colour transform and PNG encoding.
pub fn compare_oidn(
    path: &std::path::Path,
    w: usize,
    h: usize,
    passes: &Layers,
    name: &str,
    post: &Post,
) -> serde_json::Value {
    let (pixels, times) = crate::oidn::measure(path, w, h, passes);
    let frame = Linear {
        pixels,
        depth: passes.1.par_iter().map(|&d| z(d)).collect(),
    };
    finish(w, h, &frame, &format!("{name}-oidn"), post);
    times
}
pub fn develop(w: usize, h: usize, passes: Layers, spp: u32) -> Linear {
    let (mut raw, mut dep, normal, albedo) = passes;
    let n = raw.len();
    let start = std::time::Instant::now();
    raw.par_iter_mut()
        .for_each(|p| *p = p.max(Vec3::ZERO).min(Vec3::splat(70.)));
    let sample = raw;
    let mut src = sample.clone();
    let quality = (96. / spp as f32).sqrt().clamp(0.42, 2.3);
    // Remove isolated path spikes before the edge-aware wavelet passes.
    src.par_iter_mut().enumerate().for_each(|(i, out)| {
        let x = i % w;
        let y = i / w;
        if x < 1 || x + 1 == w || y < 1 || y + 1 == h {
            return;
        }
        let mut top = 0f32;
        let mut second = 0f32;
        for j in [
            i - w - 1,
            i - w,
            i - w + 1,
            i - 1,
            i + 1,
            i + w - 1,
            i + w,
            i + w + 1,
        ] {
            let l = luma(sample[j]);
            second = second.max(top.min(l));
            top = top.max(l);
        }
        let lum = luma(*out);
        if lum > 1.58 * second + 0.019 {
            let mut med = [0f32; 8];
            for (k, j) in [
                i - w - 1,
                i - w,
                i - w + 1,
                i - 1,
                i + 1,
                i + w - 1,
                i + w,
                i + w + 1,
            ]
            .into_iter()
            .enumerate()
            {
                med[k] = luma(sample[j]);
            }
            med.sort_unstable_by(f32::total_cmp);
            let cap = if top < 2.5 * med[4] + 0.02 {
                1.16 * med[4] + 0.007
            } else {
                (1.3 * second + 0.008).max(0.36 * top)
            };
            *out *= cap.min(lum) / lum;
        }
    });
    drop(sample);
    let mut dst = vec![Vec3::ZERO; n];
    for step in [1usize, 2, 4] {
        dst.par_iter_mut().enumerate().for_each(|(i, out)| {
            let x = i % w;
            let y = i / w;
            let s = src[i];
            *out = s;
            if x < step || x + step >= w || y < step || y + step >= h {
                return;
            }
            let l = luma(s);
            let a = albedo[i];
            let n = normal[i];
            let d = z(dep[i]);
            let st = w * step;
            let water = (a.x < 0.021 && a.y > 0.033 && a.z > 0.024 && n.y > 0.95)
                || a == vec3(0.024, 0.067, 0.081);
            let sigma = (0.011 + 0.19 * l) * quality / (step as f32).sqrt();
            let mut c = 1.5 * s;
            let mut sum = 1.5;
            for (j, k) in [
                (i - step, 1.),
                (i + step, 1.),
                (i - st, 1.),
                (i + st, 1.),
                (i - st - step, 0.6),
                (i + st - step, 0.6),
                (i + st + step, 0.6),
                (i - st + step, 0.6),
            ] {
                let t = src[j];
                let q = (l - luma(t)) / sigma;
                let dz = (d - z(dep[j])) / (0.012 * d * step as f32 + 0.035);
                let diff = 105. * (a - albedo[j]).length_squared()
                    + (if water { 2000. } else { 15. }) * (n - normal[j]).length_squared()
                    + q * q * 0.64
                    + dz * dz;
                let weight = k / (1. + diff * (1. + 0.45 * diff));
                sum += weight;
                c += weight * t;
            }
            *out = s.lerp(
                c / sum,
                if water {
                    0.28
                } else if step == 1 {
                    0.96
                } else if step == 2 {
                    0.78
                } else {
                    0.46
                },
            );
        });
        std::mem::swap(&mut dst, &mut src);
    }
    drop(normal);
    drop(albedo);

    drop(dst);
    dep.par_iter_mut().for_each(|d| *d = z(*d));
    let depth = dep;
    println!("Denoise {:.4}s", start.elapsed().as_secs_f64());
    Linear { pixels: src, depth }
}
// Time writes separately from the lossless encoder. Keep memory bounded even at 8K.
struct PngFile {
    file: File,
    io: Duration,
}
impl Write for PngFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let t = Instant::now();
        let n = self.file.write(buf)?;
        self.io += t.elapsed();
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
pub fn finish(w: usize, h: usize, linear: &Linear, name: &str, post: &Post) -> (f64, f64) {
    let start = std::time::Instant::now();
    let n = linear.pixels.len();
    let mut dst = vec![Vec3::ZERO; n];
    let exposure = post.exposure;
    let bloom = post.bloom;
    let haze = post.haze;
    let contrast = post.contrast;
    let sat = post.saturation;
    let shoulder = post.shoulder;
    let curve_light = |k: f32| {
        let v = (k - 0.86).max(0.);
        k + shoulder * (0.145 * (1. - (-v / 0.145).exp()) - v)
    };
    let right = shot()["sun_from_right"].as_bool().unwrap_or(false);
    let glare = post.glare;
    let sky = post.sky;
    let bank = post.scatter;
    let far_mist = post.far_mist;
    let air_warm = post.air;
    dst.par_iter_mut().enumerate().for_each(|(i, out)| {
        let d = linear.depth[i];
        let u = if right {
            (i % w) as f32 / w as f32
        } else {
            -2.
        };
        let v = (i / w) as f32 / h as f32;
        let mut x = (linear.pixels[i] * vec3(1.008, 1., 1.025) * exposure * 0.957).powf(1.005);
        let fog = 1. - (-haze * (d - 121.).max(0.).powf(0.977)).exp();
        let fog = if far_mist > 0. {
            1. - (1. - fog) * (-far_mist * (d - 1580.).max(0.) * 0.001).exp()
        } else {
            fog
        };
        let air = vec3(
            0.424 + air_warm * 0.108,
            0.607 + air_warm * 0.028,
            0.829 - air_warm * 0.064,
        )
        .lerp(
            vec3(1.36, 0.957, 0.57),
            (-((u - 1.056) / 0.34).powi(2)).exp(),
        );
        if d < 15000. {
            x = x.lerp(
                air,
                fog * (1. - (1. - bank) * (-((d - 235.) / 102.).powi(2)).exp()),
            )
        } else {
            x = if post.sky_radiance > 0. {
                x * post.sky_radiance
            } else {
                (air.lerp(x, 0.46) + 0.29) * sky * (1. + (0.08 - v) * 0.85)
            };
        }
        x += glare
            * (-((u - 1.03) / 0.18).powi(2) - (v / 0.41).powi(2)).exp()
            * vec3(0.19, 0.103, 0.034)
            * (if d > 450. { 1. } else { 0.64 });
        *out = x;
    });
    // Clamp once per pixel, then convolve independent adjacent columns together.
    // Keep both the old left-to-right reduction and its edge normalization.
    let mut src: Vec<_> = dst
        .par_iter()
        .map(|c| (*c - 1.25).clamp(Vec3::ZERO, Vec3::splat(4.)))
        .collect();
    let mut blur = vec![Vec3::ZERO; n];
    let radius = (w / 200).max(2);
    for axis in [1, w] {
        let (input, output) = if axis == 1 {
            (&src, &mut blur)
        } else {
            (&blur, &mut src)
        };
        let high = if axis == 1 { w } else { h };
        output.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            const W: usize = 8;
            let mut x = 0;
            while x < w {
                let l = if axis == 1 { x } else { y };
                let start = l.saturating_sub(radius);
                let end = (l + radius).min(high - 1);
                let first = y * w + x - l * axis;
                let mut norm = 0f32;
                if x + W <= w && (axis != 1 || (x >= radius && x + W + radius <= w)) {
                    let mut sum = [Vec3::ZERO; W];
                    for j in start..=end {
                        let q = (radius + 1 - j.abs_diff(l)) as f32;
                        let k = first + j * axis;
                        let group = &input[k..k + W];
                        for i in 0..W {
                            sum[i] += group[i] * q;
                        }
                        norm += q;
                    }
                    for i in 0..W {
                        row[x + i] = sum[i] / norm;
                    }
                    x += W;
                } else {
                    let mut sum = Vec3::ZERO;
                    for j in start..=end {
                        let q = (radius + 1 - j.abs_diff(l)) as f32;
                        sum += input[first + j * axis] * q;
                        norm += q;
                    }
                    row[x] = sum / norm;
                    x += 1;
                }
            }
        });
    }
    drop(blur);
    let data: Vec<u16> = dst
        .par_iter()
        .enumerate()
        .flat_map_iter(|(i, x)| {
            let mut y = curve((*x + bloom * src[i]) * vec3(1.013, 0.988, 0.976));
            y = Vec3::from_array(y.to_array().map(curve_light));
            y = Vec3::splat(luma(y))
                .lerp(y, sat)
                .clamp(Vec3::ZERO, Vec3::ONE)
                .powf(contrast / 2.21);
            if post.optics > 0. {
                y = crate::patina::lens(y, i, w, h, post.optics);
            }
            y.to_array().map(|k| (k * 65535. + 0.5) as u16)
        })
        .collect();
    println!("Film {:0.3}s", start.elapsed().as_secs_f64());
    drop(src);
    drop(dst);
    let img = ImageBuffer::<Rgb<u16>, _>::from_vec(w as u32, h as u32, data).unwrap();
    let delivery = post.output_width as u32;
    let img = if delivery > 0 && delivery < w as u32 {
        image::imageops::resize(
            &img,
            delivery,
            (delivery as f64 * h as f64 / w as f64).round() as u32,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let t = Instant::now();
    let file = File::create(format!("{name}.png")).unwrap();
    let mut sink = PngFile {
        file,
        io: t.elapsed(),
    };
    {
        let mut writer = BufWriter::with_capacity(1 << 20, &mut sink);
        img.write_with_encoder(image::codecs::png::PngEncoder::new(&mut writer))
            .unwrap();
        writer.flush().unwrap();
    }
    ((t.elapsed() - sink.io).as_secs_f64(), sink.io.as_secs_f64())
}
