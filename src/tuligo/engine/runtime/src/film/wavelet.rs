//! Four adjacent pixels per SIMD vector. Preserve tap order, edge padding,
//! per-pixel water selection and the original filter's three step sizes.
use glam::{Vec3, Vec4};
use rayon::prelude::*;

#[derive(Clone, Copy)]
struct Rgb(Vec4, Vec4, Vec4);
impl Rgb {
    #[inline(always)]
    fn read(src: &[Vec3], i: usize) -> Self {
        // Four packed RGB triples fit exactly in three unaligned loads.
        // Keep partial vectors and other architectures on the portable path.
        #[cfg(target_arch = "x86_64")]
        if let Some(pixels) = src[i..].first_chunk::<4>() {
            use std::arch::x86_64::{_mm_loadu_ps, _mm_shuffle_ps};
            const {
                assert!(std::mem::size_of::<Vec3>() == 12);
            }
            // SAFETY: Vec3 is repr(C) with three consecutive f32 fields.
            // first_chunk proves that all 12 floats are readable. SSE is
            // part of the x86-64 baseline. No alignment or FMA required.
            unsafe {
                let ptr = pixels.as_ptr().cast::<f32>();
                let a = _mm_loadu_ps(ptr);
                let b = _mm_loadu_ps(ptr.add(4));
                let c = _mm_loadu_ps(ptr.add(8));
                let gb = _mm_shuffle_ps::<0b01_00_10_01>(a, b);
                let rg = _mm_shuffle_ps::<0b10_01_11_10>(b, c);
                return Self(
                    _mm_shuffle_ps::<0b10_00_11_00>(a, rg).into(),
                    _mm_shuffle_ps::<0b11_01_10_00>(gb, rg).into(),
                    _mm_shuffle_ps::<0b11_00_11_01>(gb, c).into(),
                );
            }
        }
        let [a, b, c, d] = lanes(src, i);
        Self(
            Vec4::new(a.x, b.x, c.x, d.x),
            Vec4::new(a.y, b.y, c.y, d.y),
            Vec4::new(a.z, b.z, c.z, d.z),
        )
    }
    #[inline(always)]
    fn distance(self, b: Self) -> Vec4 {
        let (x, y, z) = (self.0 - b.0, self.1 - b.1, self.2 - b.2);
        x * x + y * y + z * z
    }
    #[inline(always)]
    fn luma(self) -> Vec4 {
        self.0 * 0.25 + self.1 * 0.65 + self.2 * 0.1
    }
}
// Tail lanes are discarded. At the end of the buffer repeat the last sample.
#[inline(always)]
fn lanes<T: Copy>(src: &[T], i: usize) -> [T; 4] {
    match src[i..].first_chunk::<4>() {
        Some(v) => *v,
        None => tail(src, i),
    }
}
#[cold]
#[inline(never)]
fn tail<T: Copy>(src: &[T], i: usize) -> [T; 4] {
    std::array::from_fn(|k| src[(i + k).min(src.len() - 1)])
}
// The second-largest neighbour can only increase. Once two samples
// exclude a spike, remaining taps and the median cannot change the result.
pub(super) fn despike(w: usize, h: usize, src: &[Vec3], dst: &mut [Vec3]) {
    let rows = super::tile_pixels(w * h).div_ceil(w);
    dst.par_chunks_mut(w)
        .with_max_len(rows)
        .enumerate()
        .for_each(|(y, row)| {
            let start = y * w;
            row.copy_from_slice(&src[start..start + w]);
            if y == 0 || y + 1 == h || w < 3 {
                return;
            }
            for (x, out) in row[1..w - 1].iter_mut().enumerate() {
                let i = start + 1 + x;
                let lum = super::luma(*out);
                if lum <= 0.019 {
                    continue;
                }
                let mut top = 0f32;
                let mut second = 0f32;
                let indices = [
                    i - w - 1,
                    i - w,
                    i - w + 1,
                    i - 1,
                    i + 1,
                    i + w - 1,
                    i + w,
                    i + w + 1,
                ];
                for j in indices {
                    let l = super::luma(src[j]);
                    second = second.max(top.min(l));
                    top = top.max(l);
                    if lum <= 1.58 * second + 0.019 {
                        break;
                    }
                }
                if lum > 1.58 * second + 0.019 {
                    let mut med = indices.map(|j| super::luma(src[j]));
                    med.sort_unstable_by(f32::total_cmp);
                    let cap = if top < 2.5 * med[4] + 0.02 {
                        1.16 * med[4] + 0.007
                    } else {
                        (1.3 * second + 0.008).max(0.36 * top)
                    };
                    *out *= cap.min(lum) / lum;
                }
            }
        });
}
pub(super) fn pass(
    w: usize,
    h: usize,
    src: &[Vec3],
    dst: &mut [Vec3],
    normal: &[Vec3],
    albedo: &[Vec3],
    depth: &[f32],
    quality: f32,
    step: usize,
) {
    if h <= step * 2 || w <= step * 2 {
        dst.copy_from_slice(src);
        return;
    }
    let st = w * step;
    let root_step = Vec4::splat((step as f32).sqrt());
    let strength = match step {
        1 => 0.96,
        2 => 0.78,
        _ => 0.46,
    };
    let rows = super::tile_pixels(w * h).div_ceil(w);
    dst.par_chunks_exact_mut(w)
        .with_min_len((rows / 4).max(1))
        .with_max_len(rows)
        .enumerate()
        .for_each(|(y, row)| {
            let start = y * w;
            if y < step || y + step >= h {
                row.copy_from_slice(&src[start..start + w]);
                return;
            }
            row[..step].copy_from_slice(&src[start..start + step]);
            row[w - step..].copy_from_slice(&src[start + w - step..start + w]);
            let end = w - step;
            for x in (step..end).step_by(4) {
                let i = start + x;
                let s = Rgb::read(src, i);
                let a = Rgb::read(albedo, i);
                let n = Rgb::read(normal, i);
                let d = Vec4::from_array(lanes(depth, i));
                let l = s.luma();
                let water = (a.0.cmplt(Vec4::splat(0.021))
                    & a.1.cmpgt(Vec4::splat(0.033))
                    & a.2.cmpgt(Vec4::splat(0.024))
                    & n.1.cmpgt(Vec4::splat(0.95)))
                    | (a.0.cmpeq(Vec4::splat(0.024))
                        & a.1.cmpeq(Vec4::splat(0.067))
                        & a.2.cmpeq(Vec4::splat(0.081)));
                let factor = Vec4::select(water, Vec4::splat(2000.), Vec4::splat(15.));
                let mix = Vec4::select(water, Vec4::splat(0.28), Vec4::splat(strength));
                let sigma = (0.011 + 0.19 * l) * quality / root_step;
                let zscale = 0.012 * d * step as f32 + 0.035;
                let (mut r, mut g, mut b) = (1.5 * s.0, 1.5 * s.1, 1.5 * s.2);
                let mut sum = Vec4::splat(1.5);
                for (j, k) in taps(i, step, st) {
                    let t = Rgb::read(src, j);
                    let q = (l - t.luma()) / sigma;
                    let dz = (d - Vec4::from_array(lanes(depth, j))) / zscale;
                    let diff = 105. * a.distance(Rgb::read(albedo, j))
                        + factor * n.distance(Rgb::read(normal, j))
                        + q * q * 0.64
                        + dz * dz;
                    let weight = Vec4::splat(k) / (1. + diff * (1. + 0.45 * diff));
                    sum += weight;
                    r += weight * t.0;
                    g += weight * t.1;
                    b += weight * t.2;
                }
                let blend = |v: Vec4, c: Vec4| v * (1. - mix) + (c / sum) * mix;
                let (r, g, b) = (blend(s.0, r), blend(s.1, g), blend(s.2, b));
                for k in 0..(end - x).min(4) {
                    row[x + k] = Vec3::new(r[k], g[k], b[k]);
                }
            }
        });
}
#[inline(always)]
fn taps(i: usize, s: usize, t: usize) -> [(usize, f32); 8] {
    [
        (i - s, 1.),
        (i + s, 1.),
        (i - t, 1.),
        (i + t, 1.),
        (i - t - s, 0.6),
        (i + t - s, 0.6),
        (i + t + s, 0.6),
        (i - t + s, 0.6),
    ]
}

#[test]
fn packed_rgb_preserves_distinct_channels_and_short_tails() {
    let src = (0..7)
        .map(|i| Vec3::new(i as f32, 20. + i as f32, 40. + i as f32))
        .collect::<Vec<_>>();
    for i in 0..src.len() {
        let Rgb(r, g, b) = Rgb::read(&src, i);
        for k in 0..4 {
            assert_eq!(Vec3::new(r[k], g[k], b[k]), src[(i + k).min(src.len() - 1)]);
        }
    }
}
#[test]
fn simd_matches_scalar_at_water_edges_and_partial_rows() {
    for w in [1, 3, 5, 7, 12, 13, 14, 15, 33] {
        let h = 13;
        let src = (0..w * h)
            .map(|i| Vec3::new((i as f32 * 0.1).sin().abs(), 0.4, (i % 7) as f32 / 9.))
            .collect::<Vec<_>>();
        let normal = vec![Vec3::Y; w * h];
        let albedo = (0..w * h)
            .map(|i| {
                if i % 3 == 0 {
                    Vec3::new(0.024, 0.067, 0.081)
                } else {
                    Vec3::splat(0.3)
                }
            })
            .collect::<Vec<_>>();
        let depth = (0..w * h)
            .map(|i| {
                if i % 13 == 0 {
                    20000.
                } else {
                    4.0 + 0.001 * i as f32
                }
            })
            .collect::<Vec<_>>();
        let quality = 1.22;
        for (step, strength) in [(1, 0.96), (2, 0.78), (4, 0.46)] {
            let mut expected = src.clone();
            let st = step * w;
            if w > 2 * step {
                for y in step..h - step {
                    let start = y * w;
                    let row = &mut expected[start..start + w];
                    for u in step..w - step {
                        let i = start + u;
                        let a = albedo[i];
                        let n = normal[i];
                        let water = (a.x < 0.021 && a.y > 0.033 && a.z > 0.024 && n.y > 0.95)
                            || a == Vec3::new(0.024, 0.067, 0.081);
                        let l = super::luma(src[i]);
                        let sigma = (0.011 + 0.19 * l) * quality / (step as f32).sqrt();
                        let mut c = 1.5 * src[i];
                        let mut sum = 1.5;
                        for (j, k) in taps(i, step, st) {
                            let q = (l - super::luma(src[j])) / sigma;
                            let dz =
                                (depth[i] - depth[j]) / (0.012 * depth[i] * step as f32 + 0.035);
                            let diff = 105. * (a - albedo[j]).length_squared()
                                + (if water { 2000. } else { 15. })
                                    * (n - normal[j]).length_squared()
                                + q * q * 0.64
                                + dz * dz;
                            let wt = k / (1. + diff * (1. + 0.45 * diff));
                            sum += wt;
                            c += wt * src[j];
                        }
                        row[u] = src[i].lerp(c / sum, if water { 0.28 } else { strength });
                    }
                }
            }
            let mut actual = vec![Vec3::ZERO; w * h];
            pass(
                w,
                h,
                &src,
                &mut actual,
                &normal,
                &albedo,
                &depth,
                quality,
                step,
            );
            assert_eq!(actual, expected, "width={w} step={step}");
        }
    }
}
