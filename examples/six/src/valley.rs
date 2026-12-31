use super::*;

// A synthetic alpine watershed. Coloured surfaces meet on elevation contours.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    let strata = [
        ("Sand", [0.811, 0.57, 0.278]),
        ("Field", [0.47, 0.597, 0.128]),
        ("Hill", [0.167, 0.399, 0.106]),
        ("Fir", [0.044, 0.229, 0.123]),
        ("Slate", [0.102, 0.212, 0.226]),
        ("Rock", [0.285, 0.388, 0.405]),
        ("Ice", [0.62, 0.801, 0.887]),
        ("Snow", [0.96, 0.98, 1.]),
    ];
    for (m, c) in strata {
        k.mat(m, c, 0.013, 0.76)
    }
    k.mat("Stream", [0.012, 0.373, 0.604], 0.142, 0.181);
    k.mat("Tree", [0.012, 0.113, 0.061], 0.027, 0.62);
    let river = |y: f64| 0.69 * (y * 2.006 + 0.26).sin() + 0.112 * (y * 4.7).sin() - 0.059;
    let relief = |x: f64, y: f64| {
        let d = (x - river(y)).abs();
        let mut h = 0.029;
        for (a, b, r, s) in [
            (-1.756, 1.285, 1.718, 1.635),
            (1.487, 1.553, 1.426, 1.344),
            (-0.967, 1.887, 1.138, 1.415),
            (1.985, 0.429, 1.319, 1.28),
            (-2.185, -0.263, 1.337, 1.14),
            (1.961, -1.52, 0.989, 0.871),
            (-1.873, -1.926, 1.132, 0.949),
        ] {
            let t = (x - a).hypot((y - b) * 1.193);
            let ang = (y - b).atan2(x - a);
            let modulator = 1.
                + 0.096 * (ang * 7. + t * 1.882).sin()
                + 0.064 * (11. * ang - t).cos()
                + 0.047 * (19. * ang).sin();
            h += s * (1. - t * modulator / r).max(0.).powf(1.215);
        }
        let bumps = 0.032 * (7. * x + 3. * y).cos()
            + 0.019 * (17. * y - 11. * x).sin()
            + 0.008 * (22. * x + 24. * y).cos();
        ((d - 0.245) * 1.018)
            .min(0.113 + (h + bumps) * 0.635)
            .max(-0.16)
    };
    let mut old = 0.;
    for (j, (m, _)) in strata.iter().enumerate() {
        let threshold = [0., 0.061, 0.181, 0.296, 0.426, 0.556, 0.717, 0.821][j];
        old += threshold;
        let surface = |x: f64, y: f64| {
            let h = relief(x, y);
            [x, y, (0.4 + h + 0.106 * (j as f64 * h - old)).max(0.098)]
        };
        let mut g: Vec<Vec<P>> = grad(66)
            .map(|v| {
                grad(66)
                    .map(|u| surface(u * 5. - 2.5, v * 5. - 2.5))
                    .collect()
            })
            .collect();
        if j == 0 {
            for row in &mut g {
                let y = row[0][1];
                row.insert(0, [-2.5, y, 0.06]);
                row.push([2.5, y, 0.06]);
            }
            for d in [-1., 1.] {
                let side = (0..69)
                    .map(|i| [-2.501 + 5.002 * i as f64 / 68., 2.5 * d, 0.059])
                    .collect();
                if d < 0. {
                    g.insert(0, side)
                } else {
                    g.push(side)
                }
            }
        }
        k.add(
            "Elevation",
            m,
            "surface",
            O,
            json!({"grid":g,"subdivisions":if j==0{1}else{2}}),
        )
    }
    k.block("Base", "Ink", [0., 0., -0.027], [5.017, 5.017, 0.216]);
    k.block("Cut", "Gold", [0., 0., 0.029], [5.023, 5.023, 0.019]);
    let g = grad(82)
        .map(|u| {
            let y = u * 5. - 2.5;
            vec![[river(y) - 0.423, y, 0.406], [river(y) + 0.423, y, 0.406]]
        })
        .collect();
    k.sheet("River", "Stream", g, 0.012, 2);
    for d in [-1., 1.] {
        k.block(
            "Waterline",
            "Stream",
            [river(d * 2.5), 2.5 * d, 0.087],
            [0.506, 0.004, 0.32],
        )
    }
    for i in 0..266 {
        let x = noise(i) * 4.788 - 2.394;
        let y = noise(1772 + i) * 4.74 - 2.37;
        let h = relief(x, y);
        if h < 0.116 || h > 0.435 || ((y + 0.604).abs() < 0.217 && x.abs() < 1.64) {
            continue;
        }
        let z =
            0.369 + h + 0.098 * ((h - 0.061).max(0.) + (h - 0.181).max(0.) + (h - 0.296).max(0.));
        let r = 0.04 + 0.056 * noise(i + 362);
        k.turned(
            "Conifer",
            if i % 4 == 0 { "Fir" } else { "Tree" },
            [x, y, z - 0.049],
            &[[0., r * 0.31], [0.092, r], [0.096 + r * 2.95, 0.003]],
            8,
        );
    }
    let y = -0.604;
    let x = river(y);
    for d in [-1., 1.] {
        k.block(
            "Pier",
            "Ivory",
            [x + d * 0.354, y, 0.38],
            [0.078, 0.219, 0.321],
        );
        let mut arch = vec![];
        for i in 0..=12 {
            let a = (i as f64 / 6. - 1.) * 0.822;
            let h = (1. - (a / 0.823).powi(2)) * 0.174;
            arch.push([x + a, y + d * 0.086, 0.699 + h]);
            k.cyl(
                "Post",
                "Red",
                [x + a, y + d * 0.086, 0.664],
                0.012,
                h + 0.041,
            )
        }
        k.wire("Bridge", "Red", &arch, 0.023);
    }
    k.block("Road", "Ink", [x, y, 0.635], [1.802, 0.193, 0.048]);
    for i in 0..19 {
        k.block(
            "Plank",
            "Ivory",
            [x - 0.821 + i as f64 * 0.091, y, 0.68],
            [0.084, 0.185, 0.011],
        )
    }
    k.project(
        [0.335, 0.506, 0.538],
        0.433,
        vec![
            shot([5.038, -9.95, 9.24], [0., 0., 0.446], 59.),
            shot([0.02, -0.35, 13.4], [0., 0., 0.4], 58.),
        ],
    )
}
