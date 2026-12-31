use super::*;

// Portable radio with a patterned grille and tuning scale.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Cabinet", [0.35, 0.112, 0.037], 0.02, 0.32);
    k.mat("Enamel", [0.02, 0.286, 0.259], 0.22, 0.206);
    k.mat("Metal", [0.72, 0.64, 0.463], 0.9, 0.22);
    k.mat("Bakelite", [0.12, 0.035, 0.009], 0.04, 0.39);
    shell(
        &mut k,
        "Case",
        "Enamel",
        [0., 0., 0.936],
        [1.51, 0.476, 0.841],
        0.25,
    );
    shell(
        &mut k,
        "Bezel",
        "Gold",
        [0., -0.364, 0.938],
        [1.461, 0.138, 0.789],
        0.23,
    );
    shell(
        &mut k,
        "Front",
        "Cabinet",
        [0., -0.394, 0.938],
        [1.435, 0.131, 0.759],
        0.24,
    );
    for d in [-1., 1.] {
        shell(
            &mut k,
            "Foot",
            "Rubber",
            [1.07 * d, 0., 0.102],
            [0.205, 0.288, 0.1],
            0.42,
        );
        k.block(
            "Handle",
            "Gold",
            [d * 1.091, 0., 1.69],
            [0.074, 0.103, 0.581],
        );
        k.block(
            "Anchor",
            "Ink",
            [d * 1.091, 0., 1.768],
            [0.186, 0.203, 0.038],
        );
        k.wire(
            "Curve",
            "Gold",
            &[
                [1.091 * d, 0., 2.226],
                [1.076 * d, 0., 2.344],
                [0.988 * d, 0., 2.38],
                [0.82 * d, 0., 2.38],
            ],
            0.047,
        );
    }
    shell(
        &mut k,
        "Grip",
        "Bakelite",
        [0., 0., 2.381],
        [0.946, 0.096, 0.093],
        0.36,
    );
    for d in [-1., 1.] {
        k.wire(
            "End",
            "Gold",
            &[[0.854 * d, 0., 2.381], [0.899 * d, 0., 2.381]],
            0.114,
        )
    }
    for i in 0..5 {
        k.block(
            "Key",
            if i == 0 { "Red" } else { "Ivory" },
            [0.135 + i as f64 * 0.159, -0.231, 1.767],
            [0.132, 0.184, 0.084],
        )
    }
    let cx = -0.605;
    face(&mut k, "Enamel", [cx, -0.49, 0.93], 0.677, 0.065);
    trim(&mut k, "Gold", [cx, -0.553, 0.93], 0.655, 0.029);
    trim(&mut k, "Ink", [cx, -0.554, 0.93], 0.607, 0.009);
    for j in -10..=10 {
        for i in -9..=9 {
            let x = (i as f64 + 0.5 * (j % 2) as f64) * 0.063;
            let z = j as f64 * 0.055;
            if x.hypot(z) < 0.582 {
                face(&mut k, "Rubber", [x + cx, -0.552, 0.93 + z], 0.023, 0.005)
            }
        }
    }
    face(&mut k, "Gold", [cx, -0.559, 0.93], 0.111, 0.014);
    face(&mut k, "Ink", [cx, -0.573, 0.93], 0.083, 0.012);
    for j in -2..=2 {
        let x = j as f64 * 0.019;
        let h = 0.047 - x.abs() * 0.72;
        k.block(
            "Signal",
            "Gold",
            [cx + x, -0.587, 0.93 - h],
            [0.009, 0.009, 2. * h],
        )
    }
    let x = 0.737;
    for (m, y, r) in [
        ("Gold", -0.51, 0.474),
        ("Ink", -0.562, 0.444),
        ("Enamel", -0.578, 0.374),
        ("Ivory", -0.596, 0.347),
    ] {
        face(
            &mut k,
            m,
            [x, y, 1.137],
            r,
            if m == "Gold" { 0.053 } else { 0.019 },
        )
    }
    for i in 0..53 {
        let a = PI * (1.22 - i as f64 * 1.44 / 52.);
        let p = |r: f64| [x + r * a.cos(), -0.619, 1.137 + r * a.sin()];
        k.wire(
            "Tick",
            "Ink",
            &[p(if i % 4 == 0 { 0.215 } else { 0.271 }), p(0.319)],
            if i % 4 == 0 { 0.009 } else { 0.004 },
        );
        if i % 4 == 0 {
            k.bead("Marker", "Ivory", p(0.408), 0.012)
        }
    }
    k.wire(
        "Needle",
        "Red",
        &[[x, -0.627, 1.137], [x + 0.141, -0.627, 1.39]],
        0.012,
    );
    face(&mut k, "Gold", [x, -0.618, 1.137], 0.087, 0.046);
    face(&mut k, "Ink", [x, -0.664, 1.137], 0.057, 0.01);
    for d in [-1., 1.] {
        let x = 0.744 + d * 0.315;
        face(&mut k, "Ink", [x, -0.511, 0.472], 0.187, 0.061);
        face(&mut k, "Gold", [x, -0.571, 0.472], 0.16, 0.114);
        face(&mut k, "Ivory", [x, -0.686, 0.472], 0.135, 0.011);
        k.block("Level", "Ink", [x, -0.697, 0.531], [0.021, 0.008, 0.069]);
        for i in 0..36 {
            let a = TAU * i as f64 / 36.;
            face(
                &mut k,
                "Metal",
                [x + 0.159 * a.cos(), -0.585, 0.472 + 0.159 * a.sin()],
                0.008,
                0.086,
            )
        }
    }
    k.project(
        [0.672, 0.319, 0.162],
        0.42,
        vec![
            shot([3.54, -7.73, 3.17], [0., 0., 1.16], 71.),
            shot([-0.4, -5.25, 2.35], [0.372, -0.58, 1.03], 82.),
        ],
    )
}
