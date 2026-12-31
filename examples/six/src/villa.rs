use super::*;

// Courtyard house. Z levels are shared by facade, roof and glazing.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    for (m, c) in [
        ("Plaster", [0.89, 0.821, 0.657]),
        ("Stone", [0.431, 0.396, 0.33]),
        ("Cedar", [0.413, 0.15, 0.046]),
        ("Oak", [0.684, 0.342, 0.115]),
        ("Sage", [0.145, 0.261, 0.057]),
        ("Pine", [0.031, 0.099, 0.046]),
        ("Leaf", [0.089, 0.183, 0.057]),
    ] {
        k.mat(m, c, 0.02, 0.63)
    }
    k.mat("Window", [0.046, 0.123, 0.171], 0.72, 0.108);
    k.mat("Pool", [0.016, 0.29, 0.367], 0.44, 0.116);
    k.block("Ground", "Sage", [0., 0., -1.269], [120., 120., 0.248]);
    k.block("Terrace", "Stone", [0., -0.06, -0.16], [19., 9.8, 0.481]);
    k.block("Water", "Pool", [0., -9., -0.766], [16., 8., 0.789]);
    for d in [-1., 1.] {
        k.block(
            "Coping",
            "Plaster",
            [8.17 * d, -9., -0.17],
            [0.35, 8.23, 0.26],
        );
        k.block(
            "Patio",
            "Stone",
            [9.73 * d, -9., -0.17],
            [2.76, 8.23, 0.239],
        );
    }
    k.block(
        "Deck",
        "Plaster",
        [0., -4.972, -0.04],
        [16.66, 0.207, 0.146],
    );
    k.block(
        "Deck",
        "Plaster",
        [0., -13.128, -0.169],
        [16.664, 0.307, 0.26],
    );
    k.block(
        "Border",
        "Stone",
        [0., -13.151, -1.029],
        [16.8, 0.39, 1.033],
    );
    k.block("Underwater", "Lagoon", [0., -9., -0.852], [16., 8., 0.081]);
    for (x, y, z, w, d, t) in [
        (0., 0., 0.31, 17., 7., 0.438),
        (-0.422, 0.12, 3.83, 17.52, 7.61, 0.414),
        (-1.57, 0.07, 7.14, 14.53, 7.214, 0.312),
    ] {
        k.block("Slab", "Plaster", [x, y, z], [w, d, t]);
        k.block(
            "Soffit",
            "Cedar",
            [x, y, z - 0.066],
            [w - 0.136, d - 0.16, 0.072],
        );
    }
    for i in 0..3 {
        k.block(
            "Stair",
            "Plaster",
            [1., -4.23 + i as f64 * 0.32, 0.098],
            [7.3, 0.32, 0.217 * (i + 1) as f64],
        );
    }
    for (x, y, z, w, d, h) in [
        (0., 0.55, 0.745, 15.63, 5.5, 3.066),
        (-1.47, 0.28, 4.24, 12.535, 5.636, 2.84),
    ] {
        k.block("Glass", "Window", [x, y, z], [w, d, h]);
        for i in 0..=12 {
            let px = x + w * i as f64 / 12. - w * 0.5;
            k.block(
                "Post",
                "Ink",
                [px, y - d * 0.5 - 0.031, z],
                [0.078, 0.105, h],
            );
            k.block(
                "Reveal",
                "Ink",
                [px, y - d * 0.5 - 0.068, z + h - 0.497],
                [w / 12., 0.041, 0.066],
            );
        }
        for i in 0..=5 {
            k.block(
                "Frame",
                "Ink",
                [x + w * 0.5, y - d * 0.5 + i as f64 * d / 5., z],
                [0.105, 0.091, h],
            )
        }
    }
    k.block(
        "StoneTower",
        "Stone",
        [-5.198, -2.48, 0.371],
        [2.524, 1.841, 7.391],
    );
    for j in 0..22 {
        k.block(
            "Ashlar",
            if j % 3 == 0 { "Stone" } else { "Plaster" },
            [-5.19, -3.42, 0.596 + j as f64 * 0.323],
            [2.578, 0.15, 0.314],
        );
    }
    for (x, z, n) in [
        (-8.15, 0.75, 13),
        (4.173, 0.75, 21),
        (-3.668, 4.237, 25),
        (3.13, 4.237, 10),
    ] {
        for i in 0..n {
            k.block(
                "Screen",
                if i % 4 == 1 { "Oak" } else { "Cedar" },
                [x + i as f64 * 0.187, -2.89, z],
                [0.104, 0.403, if z < 1. { 3.026 } else { 2.85 }],
            )
        }
    }
    for x in [-8.218, -3.78, 3.84, 7.939] {
        k.block(
            "Column",
            "Plaster",
            [x, -3.068, 0.741],
            [0.299, 0.529, 3.055],
        )
    }
    for i in 0..9 {
        k.block(
            "Pergola",
            "Cedar",
            [5.782 + 0.327 * i as f64, 0., 6.879],
            [0.139, 6.13, 0.301],
        )
    }
    k.block("Fascia", "Plaster", [8.589, 0., 4.2], [0.285, 6.147, 3.056]);
    for i in 0..11 {
        k.block(
            "Baluster",
            "Ink",
            [-3.41 + 0.645 * i as f64, -3.385, 4.206],
            [0.044, 0.044, 1.01],
        );
    }
    for z in [4.544, 4.872, 5.221] {
        k.block("Rail", "Ink", [-0.185, -3.385, z], [6.549, 0.056, 0.05])
    }
    // A pair of timber loungers.
    for x in [-6.468, -4.64] {
        k.block("Daybed", "Cedar", [x, -4.098, 0.234], [1.516, 0.741, 0.204]);
        k.block("Seat", "Ivory", [x, -4.098, 0.438], [1.567, 0.772, 0.142]);
        k.oval(
            "Pillow",
            "Red",
            [x - 0.536, -4.098, 0.66],
            [0.199, 0.336, 0.168],
        );
    }
    for (j, (x, y, h)) in [
        (-9.724, -3.82, 6.63),
        (9.743, 1., 7.6),
        (10.383, -3.91, 4.3),
        (-11.6, 1., 8.),
        (-8.7, 5., 9.16),
        (5.6, 7.63, 8.2),
        (-14.1, -7., 7.25),
        (12.1, -6.8, 7.56),
    ]
    .into_iter()
    .enumerate()
    {
        k.cyl("Trunk", "Cedar", [x, y, -0.148], 0.03 * h, h * 0.82);
        for i in 0..19 {
            let a = i as f64 * 2.4;
            let r = h * 0.229 * noise(i + 32 * j as i32).sqrt();
            let tx = x + r * a.cos();
            let ty = y + r * a.sin();
            let tz = h * (0.75 + 0.22 * noise(i + 117)) - r * 0.314;
            k.wire("Branch", "Cedar", &[[x, y, h * 0.469], [tx, ty, tz]], 0.055);
            k.oval(
                "Crown",
                ["Pine", "Leaf", "Sage"][i as usize % 3],
                [tx, ty, tz],
                [h * 0.159, h * 0.148, h * 0.115],
            );
        }
    }
    for i in 0..65 {
        let x = if i % 2 == 0 { -1. } else { 1. } * (8.555 + noise(i) * 2.956);
        k.oval(
            "Hedge",
            if i % 3 == 0 { "Leaf" } else { "Pine" },
            [x, -12.82 + noise(i + 221) * 10., 0.217],
            [0.45, 0.527, 0.225 + noise(i + 784) * 0.943],
        )
    }
    for i in 0..22 {
        let x = -50. + 4. * i as f64;
        k.oval(
            "Hill",
            "Pine",
            [x, 25. + 6. * noise(i), -2.5],
            [9., 7., 5.4 + noise(i + 8) * 6.7],
        );
    }
    k.cyl("Umbrella", "Ink", [-5.64, -4.32, 0.278], 0.042, 2.35);
    for i in 0..12 {
        let a = i as f64 * TAU / 12.;
        let g = grad(5)
            .map(|u| {
                grad(4)
                    .map(|v| {
                        let r = 1.673 * u + 0.012;
                        [
                            -5.64 + r * (a + v * PI / 6.).cos(),
                            -4.32 + r * (a + v * PI / 6.).sin(),
                            2.729 - 0.516 * u.powf(1.54) + 0.085 * u * (PI * v).sin(),
                        ]
                    })
                    .collect()
            })
            .collect();
        k.sheet(
            "Parasol",
            if i % 2 == 0 { "Ivory" } else { "Red" },
            g,
            0.02,
            2,
        );
    }
    k.bead("Cap", "Ink", [-5.64, -4.32, 2.744], 0.068);
    for (x, y, z, w) in [
        (5.984, -3.922, 0.321, 4.746),
        (-1.613, -3.413, 4.243, 3.237),
    ] {
        k.block("Planter", "Stone", [x, y, z], [w, 0.542, 0.46]);
        for i in 0..19 {
            k.oval(
                "Boxwood",
                if i % 3 == 1 { "Sage" } else { "Leaf" },
                [x + w * (i as f64 / 19. - 0.473), y, z + 0.48],
                [0.23, 0.262, 0.171 + 0.223 * noise(i)],
            )
        }
    }
    k.project(
        [0.382, 0.583, 0.768],
        0.49,
        vec![
            shot([10.8, -22.7, 7.14], [0.02, -1.25, 3.04], 37.),
            shot([-4.092, -16.994, 2.24], [-0.077, -1.5, 3.08], 27.),
        ],
    )
}
