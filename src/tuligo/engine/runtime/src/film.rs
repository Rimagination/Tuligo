//! Guided radiance cleanup, aerial perspective and output colour. All CPU work is parallel Rust.
pub(crate) mod aov;
mod bloom;
mod river_lights;
mod scheduler;
mod wavelet;
mod workspace;
use crate::settings::*;
use glam::{vec3, Vec3};
use image::{ImageBuffer, Rgb};
use rayon::prelude::*;
pub use scheduler::Scheduler;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    time::{Duration, Instant},
};
pub use workspace::{Stats, Workspace};
pub type Layers = (Vec<Vec3>, Vec<f32>, Vec<Vec3>, Vec<Vec3>);

// Camera-space film offsets. Y points up, unlike the output pixel rows.
fn sensor_shift(camera: &serde_json::Value) -> glam::Vec2 {
    glam::vec2(
        camera["shift_x"].as_f64().unwrap_or(0.) as f32,
        camera["shift_y"].as_f64().unwrap_or(0.) as f32,
    )
}

// World-space camera motion only. Reproject the primary hit through the preceding
// lens and integrate a centred shutter in linear light, inside one shot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shutter {
    from: glam::Mat3,
    offset: Vec3,
    pitch: f32,
    previous_pitch: f32,
    shift: glam::Vec2,
    previous_shift: glam::Vec2,
    fraction: f32,
    scale: f32,
}
impl Shutter {
    pub fn read(camera: &serde_json::Value) -> Option<Self> {
        camera.get("shutter_deg")?;
        Self::scaled(camera, knob("ray_scale", 1.))
    }
    fn scaled(camera: &serde_json::Value, scale: f32) -> Option<Self> {
        let angle = camera["shutter_deg"].as_f64()? as f32;
        let basis = |c: &serde_json::Value| {
            let eye = Vec3::from_array(crate::model::array(&c["eye_m"], [0.; 3]).map(|v| v as f32));
            let aim =
                Vec3::from_array(crate::model::array(&c["target_m"], [0.; 3]).map(|v| v as f32));
            let f = (aim - eye).normalize();
            let x = f.cross(Vec3::Z).normalize();
            let pitch = c["sensor_mm"].as_f64().unwrap() / c["lens_mm"].as_f64().unwrap();
            let roll = c["roll_deg"].as_f64().unwrap_or(0.).to_radians() as f32;
            let basis = glam::Mat3::from_cols(x, x.cross(f), f);
            (
                eye,
                if roll == 0. {
                    basis
                } else {
                    basis * glam::Mat3::from_rotation_z(roll)
                },
                pitch as f32,
            )
        };
        let (o, b, pitch) = basis(camera);
        let (prev, a, previous_pitch) = basis(&camera["motion_from"]);
        Some(Self {
            from: a.transpose() * b,
            offset: a.transpose() * (o - prev),
            pitch,
            previous_pitch,
            shift: sensor_shift(camera),
            previous_shift: sensor_shift(&camera["motion_from"]),
            fraction: angle / 360.,
            scale,
        })
    }
    fn integrate(self, w: usize, h: usize, src: &[Vec3], range: &[f32]) -> Vec<Vec3> {
        let width = w as f32;
        let pitch = self.pitch / width;
        let f = width / self.previous_pitch;
        src.par_iter()
            .enumerate()
            .map(|(i, c)| {
                let x = (i % w) as f32;
                let y = (i / w) as f32;
                let u = x + 0.5 - width * 0.5;
                let v = h as f32 * 0.5 - (y + 0.5);
                let film = glam::vec2(u, v) + self.shift * width;
                let hit = self.from
                    * ((film * pitch).extend(1.).normalize() * (range[i] / self.scale))
                    + self.offset;
                if hit.z <= 0.001 {
                    return *c;
                }
                let previous = hit.truncate() * (f / hit.z) - self.previous_shift * width;
                let delta = glam::vec2(previous.x - u, v - previous.y) * self.fraction;
                let len = delta.length();
                if len < 0.7 || len > 100. {
                    return *c;
                }
                let n = (len.ceil() as u32).clamp(3, 21);
                let mut out = Vec3::ZERO;
                let mut weight = 0.;
                for j in 0..n {
                    let p = delta * ((j as f32 + 0.5) / n as f32 - 0.5);
                    let a = (x + p.x).clamp(0., (w - 1) as f32);
                    let b = (y + p.y).clamp(0., (h - 1) as f32);
                    let k = a as usize + w * b as usize;
                    if range[k] < range[i] * 0.93 {
                        continue;
                    }
                    let right = k + usize::from(k % w + 1 < w);
                    let down = if k + w < src.len() { w } else { 0 };
                    out += src[k]
                        .lerp(src[right], a.fract())
                        .lerp(src[k + down].lerp(src[right + down], a.fract()), b.fract());
                    weight += 1.;
                }
                if weight > 0. {
                    out / weight
                } else {
                    *c
                }
            })
            .collect()
    }
}
#[test]
fn static_projection_is_sharp() {
    let m = Shutter {
        from: glam::Mat3::IDENTITY,
        offset: Vec3::ZERO,
        pitch: 0.7,
        previous_pitch: 0.7,
        shift: glam::Vec2::ZERO,
        previous_shift: glam::Vec2::ZERO,
        fraction: 0.5,
        scale: 1.,
    };
    let mut src = vec![Vec3::ZERO; 48];
    src[19] = Vec3::ONE;
    assert_eq!(m.integrate(8, 6, &src, &[1.; 48]), src);
    let shift = glam::vec2(0.2, -0.25);
    let still = Shutter {
        shift,
        previous_shift: shift,
        ..m
    };
    assert_eq!(still.integrate(8, 6, &src, &[1.; 48]), src);
    let pan = Shutter {
        offset: Vec3::X * 0.6,
        ..m
    };
    assert!(pan.integrate(8, 6, &src, &[1.; 48])[19].x < 1.);
}

// Linear-light, single-depth approximation. The guide stores ray length, not
// axial depth. Keep the disk pattern fixed across frames to avoid shimmer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    shift: glam::Vec2,
    distance: f32,
    sensor_over_focal: f32,
    radius_factor: f32,
    scale: f32,
}
impl Focus {
    pub fn read(camera: &serde_json::Value) -> Option<Self> {
        camera.get("focus_m")?;
        Self::scaled(camera, knob("ray_scale", 1.))
    }
    fn scaled(camera: &serde_json::Value, scale: f32) -> Option<Self> {
        let distance = camera["focus_m"].as_f64()? as f32;
        let n = camera["f_stop"].as_f64()? as f32;
        let f = camera["lens_mm"].as_f64()? as f32 * 0.001;
        let sensor = camera["sensor_mm"].as_f64()? as f32 * 0.001;
        assert!(distance > f && f > 0. && sensor > 0. && (0.5..=128.).contains(&n));
        Some(Self {
            distance,
            sensor_over_focal: sensor / f,
            shift: sensor_shift(camera),
            radius_factor: 0.5 * f * f / (sensor * n * (distance - f)),
            scale,
        })
    }
    fn radius(self, width: f32, z: f32) -> f32 {
        (width * self.radius_factor * (1. - self.distance / z)).clamp(-22., 22.)
    }
    fn develop(self, w: usize, h: usize, src: &[Vec3], range: &[f32]) -> Vec<Vec3> {
        let pitch = self.sensor_over_focal / w as f32;
        let circle: Vec<f32> = range
            .par_iter()
            .enumerate()
            .map(|(i, d)| {
                let x = ((i % w) as f32 + 0.5 - w as f32 * (0.5 - self.shift.x)) * pitch;
                let y = ((i / w) as f32 + 0.5 - h as f32 * 0.5 - w as f32 * self.shift.y) * pitch;
                self.radius(w as f32, d / (self.scale * (1. + x * x + y * y).sqrt()))
            })
            .collect();
        const N: usize = 64;
        let disk: [(f32, f32, f32); N] = std::array::from_fn(|j| {
            let t = ((j as f32 + 0.5) / N as f32).sqrt();
            let (s, c) = (j as f32 * 2.399_963_1).sin_cos();
            (t * c, t * s, t)
        });
        src.par_iter()
            .enumerate()
            .map(|(i, c)| {
                let r = circle[i].abs();
                if r < 0.45 {
                    return *c;
                }
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let mut sum = *c;
                let mut weight = 1.;
                for &(dx, dy, t) in &disk {
                    let u = (x + r * dx).round().clamp(0., (w - 1) as f32) as usize;
                    let v = (y + r * dy).round().clamp(0., (h - 1) as f32) as usize;
                    let j = u + v * w;
                    // Do not pull sharp foreground silhouettes into distant bokeh.
                    let k = if circle[j] < circle[i] {
                        (circle[j].abs() - t * r + 0.65).clamp(0., 1.)
                    } else {
                        1.
                    };
                    sum += src[j] * k;
                    weight += k;
                }
                c.lerp(sum / weight, (r - 0.45).min(1.))
            })
            .collect()
    }
}
#[test]
fn focal_plane_and_aperture() {
    let lens = Focus {
        shift: glam::Vec2::ZERO,
        distance: 2.,
        sensor_over_focal: 0.72,
        radius_factor: 0.01,
        scale: 1.,
    };
    assert_eq!(lens.radius(1920., 2.), 0.);
    assert!(lens.radius(1920., 1.) < 0. && lens.radius(1920., 8.) > 0.);
    let sharp = vec![Vec3::ONE; 64];
    assert_eq!(lens.develop(8, 8, &sharp, &[5.; 64]), sharp);
    assert!(Focus::read(&serde_json::json!({})).is_none());
}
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
// Only explicit EXR requests persist the linear image before display operations.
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
        pub struct Post {$( $key: f32, )+ pub lens: Option<Focus>, pub motion: Option<Shutter>,
            reflections: Option<river_lights::Reflections>}
        pub const KEYS: &[&str] = &[$(stringify!($key)),+];
        pub fn split(mut art: serde_json::Value) -> (serde_json::Value, Post) {
            let obj=art.as_object_mut().expect("art must be a JSON object");
            let post=Post{$($key:obj.remove(stringify!($key)).and_then(|v|v.as_f64())
                .map(|v|v as f32).unwrap_or($default),)+ lens:None, motion:None, reflections:None};
            (art,post)
        }
    };
}
post_controls! {
    exposure:1.14, bloom:0.12, microcontrast:0., haze:0.00061, contrast:1., saturation:1.,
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
// Leave several independent tiles per worker available for stealing even
// when Rayon initially assigns a wide stripe to a descheduled thread.
fn tile_pixels(pixels: usize) -> usize {
    pixels
        .div_ceil(rayon::current_num_threads() * 8)
        .clamp(4096, 32768)
}
pub fn develop(
    w: usize,
    h: usize,
    passes: Layers,
    spp: u32,
    ws: &mut Workspace,
    stats: &mut Stats,
) -> Linear {
    stats.begin();
    let (mut raw, mut dep, normal, albedo) = passes;
    let start = std::time::Instant::now();
    raw.par_iter_mut()
        .zip(dep.par_iter_mut())
        .with_min_len(2048)
        .with_max_len(tile_pixels(w * h))
        .for_each(|(p, d)| {
            *p = p.max(Vec3::ZERO).min(Vec3::splat(70.));
            *d = z(*d);
        });
    let sample = raw;
    let mut src = stats.buffer(&mut ws.scratch, sample.len());
    stats.mark("prepare");
    let quality = (96. / spp as f32).sqrt().clamp(0.42, 2.3);
    // Remove isolated path spikes before the edge-aware wavelet passes.
    wavelet::despike(w, h, &sample, &mut src);
    stats.mark("despike");
    // Every wavelet pass overwrites its full output, including the border.
    let mut dst = sample;
    for step in [1usize, 2, 4] {
        wavelet::pass(w, h, &src, &mut dst, &normal, &albedo, &dep, quality, step);
        std::mem::swap(&mut dst, &mut src);
        stats.mark(match step {
            1 => "wavelet_1",
            2 => "wavelet_2",
            _ => "wavelet_4",
        });
    }
    // Only retain the backing allocations. The next read overwrites all lanes.
    ws.normal = normal;
    ws.normal.clear();
    ws.albedo = albedo;
    ws.albedo.clear();

    ws.scratch = dst;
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
impl Post {
    pub fn water_lights(
        &mut self,
        w: usize,
        h: usize,
        camera: &serde_json::Value,
        art: &serde_json::Value,
    ) {
        self.reflections = river_lights::Reflections::read(w, h, camera, art);
    }
}
// Restore small variations suppressed by the denoiser before applying
// lens blur. Bound luminance to the neighbourhood and scale RGB together.
fn detail(p: &[Vec3], i: usize, w: usize, amount: f32) -> Vec3 {
    let x = p[i];
    if amount <= 0. || i < w || i + w >= p.len() || i % w == 0 || i % w == w - 1 {
        return x;
    }
    let v = luma(x);
    if v <= 0.0001 {
        return x;
    }
    let (mut lo, mut hi, mut sum) = (v, v, 0f32);
    for k in [
        i - w - 1,
        i - w,
        i - w + 1,
        i - 1,
        i + 1,
        i + w - 1,
        i + w,
        i + w + 1,
    ] {
        let y = luma(p[k]);
        lo = lo.min(y);
        hi = hi.max(y);
        sum += y;
    }
    let delta = (v - sum * 0.125) * amount.min(1.);
    let gain = (v + delta).clamp(lo, hi) / v;
    x * gain.clamp(0.78, 1.22)
}

#[test]
fn detail_keeps_flat_fields_extrema_and_chromaticity() {
    let green = vec3(0.12, 0.42, 0.08);
    let mut p = [green; 9];
    assert!((detail(&p, 4, 3, 1.) - green).length() < 1e-6);
    p[4] = green * 2.;
    assert_eq!(detail(&p, 4, 3, 1.), p[4]);
    p[0] = green * 3.;
    let bright = detail(&p, 4, 3, 0.5);
    assert!(bright.y > p[4].y && bright.y <= p[0].y);
    assert!(bright.cross(green).length() < 1e-6);
    assert_eq!(detail(&p, 4, 3, 0.), p[4]);
    assert_eq!(detail(&p, 0, 3, 1.), p[0]);
}

fn finish(w: usize, h: usize, linear: &Linear, name: &str, post: &Post) -> (f64, f64) {
    finish_cached(
        w,
        h,
        linear,
        name,
        post,
        &mut Workspace::default(),
        &mut Stats::default(),
    )
}
pub fn finish_cached(
    w: usize,
    h: usize,
    linear: &Linear,
    name: &str,
    post: &Post,
    ws: &mut Workspace,
    stats: &mut Stats,
) -> (f64, f64) {
    let right = shot()["sun_from_right"].as_bool().unwrap_or(false);
    let path = format!("{name}.png");
    finish_to(
        w,
        h,
        linear,
        post,
        ws,
        stats,
        right,
        std::path::Path::new(&path),
        false,
    )
    .unwrap()
}

fn finish_to(
    w: usize,
    h: usize,
    linear: &Linear,
    post: &Post,
    ws: &mut Workspace,
    stats: &mut Stats,
    right: bool,
    path: &std::path::Path,
    exclusive: bool,
) -> io::Result<(f64, f64)> {
    stats.begin();
    let start = std::time::Instant::now();
    let n = linear.pixels.len();
    // Materialize the intermediate film only when a following operation
    // reads neighbouring radiance. Typical stills use a single row pass.
    let spatial = post.lens.is_some() || post.motion.is_some() || post.bloom != 0.;
    let mut dst = if spatial {
        stats.buffer(&mut ws.scratch, n)
    } else {
        Vec::new()
    };
    let exposure = post.exposure;
    let bloom = post.bloom;
    let haze = post.haze;
    let contrast = post.contrast;
    let sat = post.saturation;
    let shoulder = post.shoulder;
    let curve_light = |k: f32| {
        if k <= 0.86 {
            return k;
        }
        let v = (k - 0.86).max(0.);
        k + shoulder * (0.145 * (1. - (-v / 0.145).exp()) - v)
    };
    let glare = post.glare;
    let sky = post.sky;
    let bank = post.scatter;
    let far_mist = post.far_mist;
    let air_warm = post.air;
    let shade = |i: usize| {
        let d = linear.depth[i];
        let u = if right {
            (i % w) as f32 / w as f32
        } else {
            -2.
        };
        let v = (i / w) as f32 / h as f32;
        let mut radiance = detail(&linear.pixels, i, w, post.microcontrast);
        if let Some(lights) = &post.reflections {
            radiance += lights.sample(i % w, i / w, d);
        }
        let mut x = (radiance * vec3(1.008, 1., 1.025) * exposure * 0.957).powf(1.005);
        if d < 15000. && (d <= 121. || (haze == 0. && far_mist <= 0.)) && (glare == 0. || !right) {
            return x;
        }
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
        x
    };
    dst.par_iter_mut()
        .with_min_len(1024)
        .with_max_len(tile_pixels(w * h))
        .enumerate()
        .for_each(|(i, out)| *out = shade(i));
    if let Some(lens) = post.lens {
        dst = lens.develop(w, h, &dst, &linear.depth);
    }
    if let Some(motion) = post.motion {
        dst = motion.integrate(w, h, &dst, &linear.depth);
    }
    if spatial {
        stats.mark("shade_optics");
    }
    let active = bloom != 0. && bloom::filter(w, h, &dst, ws, stats);
    let glow = active.then_some(&ws.bright);
    let mut data = stats.buffer(&mut ws.rgb, n * 3);
    // Expensive sky, optics and surface pixels need not be evenly distributed.
    // Feed small independent tiles to the next free worker.
    let tile_size = tile_pixels(n) / 2;
    data.par_chunks_mut(3 * tile_size)
        .with_max_len(1)
        .enumerate()
        .for_each(|(tile, pixels)| {
            for (offset, rgb) in pixels.chunks_exact_mut(3).enumerate() {
                let i = tile * tile_size + offset;
                let x = if spatial { dst[i] } else { shade(i) };
                let color = glow.as_ref().map_or(x, |src| x + bloom * src[i]);
                let mut y = curve(color * vec3(1.013, 0.988, 0.976));
                if shoulder != 0. {
                    y = Vec3::from_array(y.to_array().map(curve_light));
                }
                y = Vec3::splat(luma(y))
                    .lerp(y, sat)
                    .clamp(Vec3::ZERO, Vec3::ONE)
                    .powf(contrast / 2.21);
                if post.optics > 0. {
                    y = crate::patina::lens(y, i, w, h, post.optics);
                }
                rgb.copy_from_slice(&y.to_array().map(|k| (k * 65535. + 0.5) as u16));
            }
        });
    if !exclusive {
        println!("Film {:0.3}s", start.elapsed().as_secs_f64());
    }
    stats.mark(if spatial { "tone" } else { "shade_tone" });
    if spatial {
        ws.scratch = dst;
    }
    let img = ImageBuffer::<Rgb<u16>, _>::from_vec(w as u32, h as u32, data).unwrap();
    let delivery = post.output_width as u32;
    let resized = (delivery > 0 && delivery < w as u32).then(|| {
        image::imageops::resize(
            &img,
            delivery,
            (delivery as f64 * h as f64 / w as f64).round() as u32,
            image::imageops::FilterType::Lanczos3,
        )
    });
    if resized.is_some() {
        stats.mark("resize");
    }
    let output = resized.as_ref().unwrap_or(&img);
    let t = Instant::now();
    let file = if exclusive {
        File::create_new(path)?
    } else {
        File::create(path)?
    };
    let mut sink = PngFile {
        file,
        io: t.elapsed(),
    };
    {
        let mut writer = BufWriter::with_capacity(1 << 20, &mut sink);
        ws.png.measure = stats.enabled();
        crate::parallel_png::film_cached(
            &mut writer,
            output.width() as usize,
            output.height() as usize,
            output.as_raw(),
            &mut ws.png,
        )?;
        writer.flush()?;
    }
    stats.png(&ws.png);
    ws.rgb = img.into_raw();
    Ok(((t.elapsed() - sink.io).as_secs_f64(), sink.io.as_secs_f64()))
}
