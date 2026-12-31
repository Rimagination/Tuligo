mod geometry;
mod styling;
use geometry::Scene;
use glam::{vec3 as p, Vec3 as V};
use std::f32::consts::{PI, TAU};
fn spline<const N: usize>(k: &[[f32; N]], t: f32) -> [f32; N] {
    let last = k.len() - 1;
    let s = t.clamp(0., 1.) * last as f32;
    let j = (s as usize).min(last - 1);
    let f = s - j as f32;
    let [a, b, c, d] = [k[j.saturating_sub(1)], k[j], k[j + 1], k[(j + 2).min(last)]];
    std::array::from_fn(|i| {
        b[i] + 0.5
            * f
            * (c[i] - a[i]
                + f * (2. * a[i] - 5. * b[i] + 4. * c[i] - d[i]
                    + f * (3. * (b[i] - c[i]) + d[i] - a[i])))
    })
}
fn g(x: f32, y: f32) -> f32 {
    (-x * x - y * y).exp()
}
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
// Horizontal sections from the chin to the crown, every 10 mm.
// Each row is half-width, sagittal center and front depth.
fn head(y: f32) -> [f32; 3] {
    let mut section = spline(
        &[
            [0., 63., 0.],
            [32., 41., 41.],
            [48., 23., 61.],
            [60., 11., 74.],
            [69., 4., 81.],
            [76., 0., 84.],
            [81., -2., 85.],
            [84., -3., 86.],
            [85., -4., 86.],
            [85., -5., 87.],
            [85., -5., 89.],
            [85., -5., 91.],
            [85., -5., 92.],
            [84., -5., 91.],
            [82., -6., 89.],
            [78., -6., 85.],
            [73., -6., 80.],
            [65., -6., 72.],
            [54., -6., 60.],
            [40., -6., 44.],
            [0., -6., 0.],
        ],
        (y + 87.) / 200.,
    );
    if y < -77. {
        let f = ((y + 87.) / 10.).clamp(0., 1.);
        let s = f.sqrt() * (0.75 + 0.25 * f);
        section = [32. * s, 61. - 20. * f, 30. * f.sqrt() + 11. * f.powf(1.4)];
    }
    if y > 103. {
        let f = ((113. - y) / 10.).clamp(0., 1.);
        section = [40. * f.sqrt(), -6., 44. * f.sqrt()];
    }
    section
}
fn smile(t: f32) -> f32 {
    -50.5 + 6.05 * t * t + 0.92 * t + 0.7 * g(t / 0.18, 0.)
}
fn detail(x: f32, y: f32) -> f32 {
    let a = x.abs();
    let dx = a - 35.;
    let cheek =
        8. * g((a - 44.) / 22., (y + 22.) / 17.) + 3.1 * g((a - 26.) / 26., (y + 29.) / 21.);
    let orbit = -7.2 * g(dx / 25., (y - 1. - 0.11 * dx) / 16.)
        + 3.4 * g(dx / 28., (y - 24. - 0.1 * dx) / 9.);
    let nose = 10.8 * g(a / 8.9, (y + 9.) / 25.)
        + 14.35 * g(a / 11.65, (y + 24.) / 8.3)
        + 6.2 * g((a - 10.) / 5., (y + 26.) / 4.9)
        - 3.4 * g((a - 7.8) / 3.1, (y + 28.6) / 1.7)
        + 1.9 * g(a / 3.2, (y + 30.) / 4.)
        - 1.2 * g(a / 3.4, (y + 38.) / 6.);
    let mouth = 4.2 * g(a / 22., (y + 48.) / 13.)
        - 3.8 * g((a - 26.) / 4., (y - smile(x / 26.)) / 4.)
        - 2.2 * g(a / 15., (y + 62.) / 3.9)
        + 3.0 * g(a / 21., (y + 71.) / 10.4);
    cheek + orbit + nose + mouth
}
fn face(x: f32, y: f32) -> f32 {
    let [w, c, d] = head(y);
    let q = (x / w.max(0.01)).clamp(-1., 1.);
    let z = (1. - q * q).max(0.).sqrt();
    c + d * z * (1. + 0.12 * q * q) + detail(x, y) * smooth(z * 3.)
}
fn on(x: f32, y: f32, d: f32) -> V {
    p(x, y, face(x, y) + d)
}
fn skin(x: f32, y: f32) -> V {
    let a = x.abs();
    let mut c = p(245., 179., 139.);
    c = c.lerp(p(255., 207., 163.), 0.71 * g(x / 59., (y - 29.) / 80.));
    c = c.lerp(
        p(235., 102., 95.),
        0.74 * g((a - 46.) / 23., (y + 23.) / 15.) + 0.46 * g(a / 13., (y + 25.) / 8.),
    );
    c = c.lerp(
        p(162., 73., 66.),
        0.72 * g((a - 36.) / 27., (y - 11. - 0.08 * (a - 36.)) / 11.),
    );
    c = c.lerp(p(210., 99., 81.), 0.45 * g((a - 31.) / 23., (y + 11.) / 7.));
    c = c.lerp(
        p(175., 67., 56.),
        0.6 * g((a - 25.) / 5., (y - smile(x / 26.)) / 4.) + 0.38 * g(a / 19., (y + 51.) / 9.),
    );
    c = c.lerp(
        p(115., 42., 36.),
        0.84 * g((a - 7.7) / 3.6, (y + 28.6 - 0.18 * (a - 8.)) / 1.65),
    );
    // Deterministic, softly edged freckle groups across nose and cheekbones.
    let cells = [
        (17., -19., 0.94),
        (22., -20.9, 0.65),
        (26., -18., 0.86),
        (32., -21., 1.26),
        (37., -18., 0.78),
        (46., -20., 1.02),
        (50., -17., 0.7),
        (53.5, -22.5, 0.87),
        (41.8, -24.5, 0.85),
        (27., -25.3, 0.59),
        (36., -27., 0.7),
        (9., -18., 0.68),
        (4.3, -21.5, 0.87),
        (54., -15.5, 0.51),
        (48., -24., 0.63),
        (43., -17.8, 0.62),
        (57., -18.3, 0.71),
    ];
    if y < -10. && y > -31. {
        for (i, (u, v, r)) in cells.iter().enumerate() {
            let (s, t) = (i as f32 * 13.3 + x.signum() * 2.5).sin_cos();
            let dist = ((a - u - 1.8 * s).powi(2) + (y - v - 1.8 * t).powi(2)).sqrt() / r;
            c = c.lerp(p(139., 61., 40.), (0.315 + 0.165 * t) * smooth(1.7 - dist));
        }
    }
    c
}
fn sculpt(sc: &mut Scene) {
    let skinmap = sc.texture("Peach", 1536, 1536, 0.51, |u, v| {
        skin(200. * u - 100., 125. - 220. * v)
    });
    let uv = |x: f32, y: f32| [(100. + x) / 200., (125. - y) / 220.];
    sc.grid("Face", skinmap, 348, 322, false, |u, v| {
        let k = 2. * u - 1.;
        let theta = k * (1.46 + (PI - 1.46) * k.powi(6));
        let y = -87. + 200. * (0.5 - 0.5 * (PI * v).cos());
        let [w, c, d] = head(y);
        let (s, t) = theta.sin_cos();
        let x = w * s;
        let z = if t > 0. { face(x, y) } else { c + d * t };
        (
            p(x, y, z),
            if t > 0. {
                uv(x, y)
            } else {
                uv(95. * x.signum(), y)
            },
        )
    });
    let neck = sc.material("Honey", 0xf4af89, 0.54, 0.);
    sc.grid("Neck", neck, 80, 40, false, |u, v| {
        let [w, y, z, d] = spline(
            &[
                [65., -153., -6., 46.],
                [42., -134., -5., 34.],
                [28., -118., -4., 27.],
                [24., -97., -3., 26.],
                [26., -76., 1., 29.],
                [31., -53., 7., 33.],
                [29., -32., 8., 30.],
            ],
            v,
        );
        let (s, t) = (TAU * u).sin_cos();
        (p(s * w, y, z + d * t), [u, v])
    });
    let inner = sc.material("Rose", 0xd97963, 0.58, 0.);
    let nostril = sc.material("Nostril", 0x762f25, 0.65, 0.);
    for side in [-1., 1.] {
        sc.oval("Ear", neck, p(side * 82., -14., 14.), p(14., 22., 10.), 40);
        sc.oval(
            "EarInner",
            inner,
            p(side * 85., -13., 18.),
            p(9., 15., 6.5),
            32,
        );
        sc.oval(
            "EarFold",
            neck,
            p(side * 81., -16., 21.),
            p(6.6, 9.5, 4.),
            32,
        );
        sc.grid("Nose", nostril, 32, 8, side < 0., |u, v| {
            let (s, c) = (TAU * u).sin_cos();
            let a = 7.8 + 3. * c * v;
            let y = -28.8 + 0.19 * (a - 8.) + s * v * 0.97 - 0.25 * c * c;
            (on(side * a, y, 0.21), [u, v])
        });
    }
    eyes(sc);
    mouth(sc);
}
fn eyes(sc: &mut Scene) {
    let cocoa = sc.material("Lashes", 0x260e19, 0.56, 0.);
    let brow = sc.material("Brows", 0x4e1d1b, 0.64, 0.);
    let warm = sc.material("Waterline", 0xbf6552, 0.45, 0.);
    let crease = sc.material("Ochre", 0x9f473e, 0.62, 0.);
    let lid = sc.material("LidPeach", 0xf2a781, 0.5, 0.);
    let glint = sc.material("Spark", 0xfffdf0, 0.13, 0.);
    let eye = sc.texture("Lagoon", 768, 512, 0.235, |u, v| {
        let x = (u - 0.5) * 54.;
        let y = (0.5 - v) * 38.;
        let (a, b) = (x + 2.5, y - 1.75);
        let r = a.hypot(b) / 15.05;
        let t = b.atan2(a);
        let border = 1. - (x / 24.).powi(2);
        let shade = smooth((border.max(0.).powf(0.7) * 17.4 + 0.125 * x - y) / 10.);
        let white =
            p(255., 247., 237.).lerp(p(232., 168., 152.), 0.62 * smooth((x.abs() - 14.) / 11.));
        let light = smooth(0.46 - b / 23.);
        let mut iris = p(14., 56., 66.).lerp(p(60., 175., 157.), light);
        iris += V::splat(
            (11. * (69. * t + r * 6.).sin()
                + 8. * (43. * t - r * 9.).cos()
                + 6. * (131. * t).sin())
                * smooth((1. - r) * 6.),
        );
        iris = iris.lerp(
            p(191., 149., 77.),
            (0.38 + 0.32 * light) * smooth((0.79 + 0.05 * (t * 19.).sin() - r) / 0.19),
        );
        iris = iris.lerp(p(13., 29., 42.), smooth((r - 0.81) / 0.15));
        iris = iris.lerp(p(9., 11., 23.), smooth((0.65 - r) / 0.055));
        let mut c = iris.lerp(white, smooth((r - 0.98) / 0.035));
        c *= 0.70 + 0.30 * shade;
        c
    });
    for side in [-1., 1.] {
        // Share the opening between the eyeball, eyelid rims and eyelashes.
        let bounds = |t: f32| {
            let c = 1.6 + 3.3 * t + 0.36 * side;
            let q = (1. - t * t).max(0.);
            (c - 12.1 * q.powf(0.73), c + 15.95 * q.powf(0.67))
        };
        let globe = |t: f32, h: f32| {
            let (l, r) = bounds(t);
            let y = l + (r - l) * h;
            let x = side * (35. + 24. * t);
            let swell = 9.1 * (1. - t * t).max(0.) * 4. * h * (1. - h);
            on(x, y, 0.54 + swell)
        };
        sc.grid("Sclera", eye, 88, 52, side < 0., |u, v| {
            let t = (u * PI - PI * 0.5).sin();
            let q = globe(t, v);
            (
                q,
                [0.5 + 24. * t / 54., 0.5 - (q.y - 1.6 - 0.36 * side) / 38.],
            )
        });
        for (a, b, r) in [(-5.8, 6.3, 1.94), (-2., 8.4, 0.72), (5.3, -4.6, 0.83)] {
            let t = (-2.5 + side * a) / 24.;
            let (l, k) = bounds(t);
            let q = globe(t, (b + 3.4 + 0.36 * side - l) / (k - l));
            sc.oval(
                "Catchlight",
                glint,
                q + p(0., 0., 0.27),
                p(r, r, r * 0.62),
                18,
            );
        }
        for upper in [true, false] {
            let sg = if upper { 1. } else { -1. };
            let rim = |t: f32| {
                let (lo, hi) = bounds(t);
                if upper {
                    hi
                } else {
                    lo
                }
            };
            sc.grid(
                "Lid",
                if upper { crease } else { lid },
                84,
                8,
                sg * side < 0.,
                |u, v| {
                    let t = (u * PI - PI * 0.5).sin();
                    let x = side * (35. + 24. * t);
                    let k = (1. - t * t).max(0.).sqrt();
                    let y = rim(t) + sg * v * k * if upper { 3.2 } else { 2.15 };
                    (
                        on(x, y, 0.78 * (1. - v) + 1.14 * (PI * v).sin() * k - 0.24 * v),
                        [u, v],
                    )
                },
            );
            sc.grid(
                "Lash",
                if upper { cocoa } else { warm },
                88,
                6,
                sg * side < 0.,
                |u, v| {
                    let t = u * 2. - 1.;
                    let k = (1. - t * t).max(0.).powf(0.48);
                    let x = side * (35. + 24. * t);
                    let w = if upper {
                        (3.65 + 1.6 * t) * k + 0.35
                    } else {
                        0.78 * k + 0.19
                    };
                    let y = rim(t) + sg * (v - 0.29) * w;
                    (on(x, y, 1.08 + k * (1.3 + 1.1 * (PI * v).sin())), [u, v])
                },
            );
        }
        for (t, dx, dy, w) in [
            (0.74, 10.8, 3.35, 1.54),
            (0.86, 9.6, 5., 1.45),
            (0.94, 8.6, 6.4, 1.44),
            (0.99, 7.2, 7., 1.14),
        ] {
            let y = bounds(t).1;
            let x = 35. + 24. * t;
            let key = |u: f32, h: f32, r: f32| {
                let a = side * (x + u * dx);
                let b = y + u * dy - 1.4 * (PI * u).sin();
                [a, b, face(a, b) + h, r, r * 0.65]
            };
            sc.strand(
                "LashWing",
                cocoa,
                &[
                    key(0., 2.25, w),
                    key(0.41, 4., w * 0.8),
                    key(0.78, 5., w * 0.4),
                    key(1., 5.5, 0.01),
                ],
                V::Z,
                10,
                12,
                0.,
            );
        }
        sc.grid("LidFold", crease, 68, 4, side < 0., |u, v| {
            let t = u * 1.8 - 0.84;
            let x = side * (35. + 24. * t);
            let y = bounds(t).1 + 4.8 - 1.8 * t + (v - 0.5) * 0.94 * (PI * u).sin();
            (on(x, y, 0.14), [u, v])
        });
        sc.grid("Brow", brow, 64, 10, side < 0., |u, v| {
            let x = side * (13. + 50. * u);
            let y = 29. + 9.3 * (PI * u * 0.91).sin() - 1.5 * u + 2.48 * side * (1. - u)
                - 4. * u.powi(4);
            let width = 6.6 * (1. - u).powf(0.58) * smooth(u / 0.07).sqrt();
            (
                on(
                    x,
                    y + width * (v - 0.5),
                    0.38 + width * 0.22 * (PI * v).sin(),
                ),
                [u, v],
            )
        });
    }
}
fn mouth(sc: &mut Scene) {
    let cavity = sc.material("Mouth", 0x4b0f1d, 0.58, 0.);
    let teeth = sc.material("Ivory", 0xffe9d4, 0.42, 0.);
    let rose = sc.material("Vermilion", 0xbc3c43, 0.48, 0.);
    let pink = sc.material("Coral", 0xe86562, 0.36, 0.);
    let edges = |t: f32| {
        let k = (1. - t * t).max(0.);
        let c = smile(t);
        (c - 3.25 * k, c + 1.65 * k)
    };
    sc.grid("Mouth", cavity, 88, 8, false, |u, v| {
        let t = u * 2. - 1.;
        let (lo, hi) = edges(t);
        (on(t * 26., lo + (hi - lo) * v, 0.48), [u, v])
    });
    sc.grid("MouthSmile", teeth, 68, 6, false, |u, v| {
        let t = (u * 2. - 1.) * 0.86;
        let (_, hi) = edges(t);
        (
            on(
                t * 26.,
                hi - 3.25 * (1. - v) * (1. - (t / 0.86).powi(4)),
                1.15,
            ),
            [u, v],
        )
    });
    for up in [true, false] {
        sc.grid("Lip", if up { rose } else { pink }, 88, 16, !up, |u, v| {
            let t = u * 2. - 1.;
            let (lo, hi) = edges(t);
            let k = (1. - t * t).max(0.);
            let y = if up {
                hi + v * (4.46 + 1.84 * g((t.abs() - 0.25) / 0.18, 0.)) * k
            } else {
                lo - v * 6.25 * k.powf(1.17)
            };
            let z = 0.84 * (1. - v)
                + k * (1.24 * (1. - v) + (if up { 2.34 } else { 3.25 }) * (PI * v).sin())
                - 0.25 * v;
            (on(t * 26., y, z), [u, v])
        });
    }
}
fn main() {
    let out =
        std::path::PathBuf::from(std::env::args_os().nth(1).expect("supply output directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut sc = Scene::default();
    sculpt(&mut sc);
    styling::dress(&mut sc);
    sc.write(&out.join("Lumi.glb"), false);
    sc.write(&out.join("Clay.glb"), true);
    // A separate studio cyclorama keeps the delivered asset background-free.
    let paper = sc.texture("Cove", 512, 512, 1., |u, v| {
        p(24., 43., 73.).lerp(p(96., 177., 179.), g((u - 0.56) / 0.29, (v - 0.51) / 0.29))
    });
    sc.grid("Studio", paper, 112, 48, false, |u, v| {
        let (s, c) = ((u - 0.5) * 3.55).sin_cos();
        (p(s * 462., (v - 0.5) * 1100., -c * 462.), [u, v])
    });
    sc.write(&out.join("Studio.glb"), false);
}
