//! Match bilinear samples on the two sides of an automatic chart cut.
//! Equalize only smooth, same-primitive boundaries, never a hard crease.
//! Tangent normals belong to different frames and must not be averaged here.
use super::*;
use glam::Vec4;
use std::collections::HashMap;

fn taps(q: Vec2, n: usize) -> [(usize, f32); 4] {
    let p = (q - Vec2::splat(0.5)).clamp(Vec2::ZERO, Vec2::splat((n - 1) as f32));
    let t = p - p.floor().min(Vec2::splat((n - 2) as f32));
    let i = (p.y as usize).min(n - 2) * n + (p.x as usize).min(n - 2);
    [
        (i, (1. - t.x) * (1. - t.y)),
        (i + 1, t.x * (1. - t.y)),
        (i + n, (1. - t.x) * t.y),
        (i + n + 1, t.x * t.y),
    ]
}

fn correct(
    img: &mut [Pixel],
    hits: &[Hit],
    tris: &[Tri],
    group: usize,
    a: Vec2,
    b: Vec2,
    n: usize,
) {
    let left = taps(a, n);
    let right = taps(b, n);
    let pairs = left.into_iter().chain(right.map(|(i, w)| (i, -w)));
    let mut delta = Vec4::ZERO;
    let mut metal = 0.;
    let mut norm = 0.;
    for (i, w) in pairs.clone() {
        if w == 0. {
            continue;
        }
        let id = hits[i].face;
        if id == EMPTY || tris[id as usize].group != group {
            return;
        }
        let p = img[i];
        let [r, g, b] = p.color;
        delta += Vec4::new(r as f32, g as f32, b as f32, p.mr[1] as f32) * w;
        metal += p.mr[2] as f32 * w;
        norm += w * w;
    }
    // Relaxed least-squares update: use the minimum squared texel change
    // for this sample pair. Neighbours share taps, so use two sweeps.
    for (i, w) in pairs {
        if w == 0. {
            continue;
        }
        let f = 0.72 * w / norm;
        let update = |v: u8, d: f32| (v as f32 - f * d).round() as u8;
        let p = &mut img[i];
        p.color = std::array::from_fn(|k| update(p.color[k], delta[k]));
        p.mr[1] = update(p.mr[1], delta.w);
        p.mr[2] = update(p.mr[2], metal);
    }
}

pub(super) fn reconcile(
    img: &mut [Pixel],
    hits: &[Hit],
    tris: &[Tri],
    uv: &[[Vec2; 3]],
    size: usize,
) -> usize {
    let key = |p: Vec3| p.to_array().map(|v| if v == 0. { 0 } else { v.to_bits() });
    let mut edges = HashMap::new();
    let mut last = None;
    let mut count = 0;
    for (t, q) in tris.iter().zip(uv) {
        if q[0] == q[1] && q[0] == q[2] {
            continue;
        }
        if last != Some(t.group) {
            edges.clear();
            last = Some(t.group);
        }
        let normal = (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0]).normalize_or_zero();
        for i in 0..3 {
            let j = (i + 1) % 3;
            let pair = (key(t.p[i]), key(t.p[j]));
            let a = q[i] * size as f32;
            let b = q[j] * size as f32;
            let Some((d, c, other)) = edges.remove(&(pair.1, pair.0)) else {
                edges.insert(pair, (a, b, normal));
                continue;
            };
            if (a == c && b == d) || normal.dot(other) < 0.94 {
                continue;
            }
            let steps = (a.distance(b).max(c.distance(d)) * 1.5).ceil().max(2.) as usize;
            for k in (0..steps).chain((0..steps).rev()) {
                let f = (k as f32 + 0.5) / steps as f32;
                correct(img, hits, tris, t.group, a.lerp(b, f), c.lerp(d, f), size);
            }
            count += 1;
        }
    }
    count
}
#[test]
fn smooth_cut_converges_without_touching_tangent_normals() {
    let t = Tri {
        p: [Vec3::ZERO, Vec3::X, Vec3::Y],
        n: [Vec3::Z; 3],
        mat: 0,
        group: 0,
        uv: None,
    };
    let t2 = Tri {
        p: [Vec3::Y, Vec3::X, Vec3::ONE - Vec3::Z],
        ..t
    };
    let uv = [
        [Vec2::ZERO, Vec2::new(0.25, 0.25), Vec2::new(0.25, 0.75)],
        [Vec2::new(0.75, 0.75), Vec2::new(0.75, 0.25), Vec2::ONE],
    ];
    let mut img: Vec<_> = (0..256)
        .map(|i| Pixel {
            color: [if i % 16 < 8 { 0 } else { 255 }; 3],
            normal: [42; 3],
            ..Pixel::default()
        })
        .collect();
    let hits = vec![
        Hit {
            face: 0,
            xy: Vec2::ZERO
        };
        256
    ];
    assert_eq!(reconcile(&mut img, &hits, &[t, t2], &uv, 16), 1);
    // The boundary passes between texel centres. Compare the bilinear
    // reconstruction at the geometric midpoint on both charts.
    let midpoint = |x| {
        taps(Vec2::new(x, 8.), 16)
            .into_iter()
            .map(|(i, w)| img[i].color[0] as f32 * w)
            .sum::<f32>()
    };
    let residual = (midpoint(4.) - midpoint(12.)).abs();
    assert!(residual < 8., "boundary residual {residual}");
    assert_eq!(img[0].color, [0; 3]);
    assert_eq!(img[255].color, [255; 3]);
    assert!(img.iter().all(|p| p.normal == [42; 3]));
    let hard = Tri {
        p: [Vec3::Y, Vec3::X, Vec3::Z],
        ..t
    };
    assert_eq!(reconcile(&mut img, &hits, &[t, hard], &uv, 16), 0);
}
