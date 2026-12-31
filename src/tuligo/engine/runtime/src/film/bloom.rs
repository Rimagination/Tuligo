use super::{tile_pixels, Stats, Workspace};
use glam::Vec3;
use rayon::prelude::*;

// Preserve tap order and each edge's normalization. The interior uses
// contiguous RGB components so LLVM can vectorize across adjacent pixels.
pub(super) fn filter(
    w: usize,
    h: usize,
    dst: &[Vec3],
    ws: &mut Workspace,
    stats: &mut Stats,
) -> bool {
    let n = w * h;
    let mut src = stats.buffer(&mut ws.bright, n);
    let active = src
        .par_iter_mut()
        .zip(dst)
        .with_min_len(1024)
        .with_max_len(tile_pixels(n))
        .map(|(out, c)| {
            *out = (*c - 1.25).clamp(Vec3::ZERO, Vec3::splat(4.));
            *out != Vec3::ZERO
        })
        .reduce(|| false, |a, b| a || b);
    stats.mark("bloom_extract");
    if !active {
        ws.bright = src;
        return false;
    }
    let mut blur = stats.buffer(&mut ws.blur, n);
    let radius = (w / 200).max(2);
    for axis in [1, w] {
        let (input, output) = if axis == 1 {
            (&src, &mut blur)
        } else {
            (&blur, &mut src)
        };
        let high = if axis == 1 { w } else { h };
        output
            .par_chunks_mut(w)
            .with_max_len(tile_pixels(n).div_ceil(w))
            .enumerate()
            .for_each(|(y, row)| {
                let mut x = 0;
                while x < w {
                    let l = if axis == 1 { x } else { y };
                    let start = l.saturating_sub(radius);
                    let end = (l + radius).min(high - 1);
                    let first = y * w + x - l * axis;
                    let mut norm = 0f32;
                    const LANES: usize = 16;
                    if x + LANES <= w && (axis != 1 || (x >= radius && x + LANES + radius <= w)) {
                        let mut sum = [0.0f32; LANES * 3];
                        for j in start..=end {
                            let q = (radius + 1 - j.abs_diff(l)) as f32;
                            let k = first + j * axis;
                            let group = &input[k..k + LANES];
                            for (v, p) in sum.chunks_exact_mut(3).zip(group) {
                                v[0] += p.x * q;
                                v[1] += p.y * q;
                                v[2] += p.z * q;
                            }
                            norm += q;
                        }
                        for (out, v) in row[x..x + LANES].iter_mut().zip(sum.chunks_exact(3)) {
                            *out = Vec3::new(v[0], v[1], v[2]) / norm;
                        }
                        x += LANES;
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
        stats.mark(if axis == 1 { "bloom_x" } else { "bloom_y" });
    }
    ws.bright = src;
    ws.blur = blur;
    true
}

#[test]
fn bloom_matches_ordered_scalar_at_edges_and_reuses_dark_frames() {
    let mut ws = Workspace::default();
    for (w, h) in [(37usize, 17usize), (1000, 11), (9, 7)] {
        let src = (0..w * h)
            .map(|i| Vec3::new((i % 17) as f32 / 4., (i % 13) as f32 / 3., 1.2))
            .collect::<Vec<_>>();
        assert!(filter(w, h, &src, &mut ws, &mut Stats::default()));
        let mut expected: Vec<_> = src
            .iter()
            .map(|v| (*v - 1.25).clamp(Vec3::ZERO, Vec3::splat(4.)))
            .collect();
        let r = (w / 200).max(2);
        for axis in [1, w] {
            expected = (0..w * h)
                .map(|i| {
                    let (l, max) = if axis == 1 { (i % w, w) } else { (i / w, h) };
                    let mut sum = Vec3::ZERO;
                    let mut total = 0.;
                    for j in l.saturating_sub(r)..=(l + r).min(max - 1) {
                        let weight = (r + 1 - j.abs_diff(l)) as f32;
                        sum += expected[i - l * axis + j * axis] * weight;
                        total += weight;
                    }
                    sum / total
                })
                .collect();
        }
        assert_eq!(ws.bright, expected);
        assert!(!filter(
            w,
            h,
            &vec![Vec3::ZERO; w * h],
            &mut ws,
            &mut Stats::default()
        ));
        assert!(ws.bright.iter().all(|p| *p == Vec3::ZERO));
    }
}
