use super::*;

// Outline in the soundboard plane. The same stations set the ribs and binding.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Spruce", [0.584, 0.254, 0.07], 0.02, 0.348);
    k.mat("Rosewood", [0.242, 0.062, 0.019], 0.02, 0.325);
    k.mat("Ebony", [0.033, 0.012, 0.006], 0.035, 0.481);
    k.mat("Nickel", [0.817, 0.769, 0.629], 0.855, 0.239);
    let outline = [
        (-2.644, 0.008),
        (-2.615, 0.279),
        (-2.467, 0.651),
        (-2.182, 0.934),
        (-1.835, 1.012),
        (-1.51, 0.946),
        (-1.153, 0.706),
        (-0.924, 0.584),
        (-0.739, 0.61),
        (-0.372, 0.737),
        (-0.086, 0.729),
        (0.194, 0.604),
        (0.391, 0.386),
        (0.473, 0.012),
    ];
    let edge = |z: f64, scale: f64| {
        let p = |x: f64, y: f64| [(x + 1.091) * scale - 1.091, y * scale, z];
        let mut line: Vec<P> = outline.iter().map(|&(x, r)| p(x, -r)).collect();
        line.extend(outline.iter().rev().map(|&(x, r)| p(x, r)));
        line.push(line[0]);
        line
    };
    k.sheet(
        "Side",
        "Rosewood",
        vec![edge(0.025, 1.), edge(0.495, 1.)],
        0.014,
        6,
    );
    for (z, m) in [(0.022, "Rosewood"), (0.5, "Spruce")] {
        k.sheet(
            "Board",
            m,
            outline
                .iter()
                .map(|&(x, r)| vec![[x, -r, z], [x, r, z]])
                .collect(),
            0.016,
            6,
        );
        for d in [-1., 1.] {
            let line: Vec<_> = outline.iter().map(|&(x, r)| [x, d * r, z]).collect();
            let b = k.parts.len();
            k.wire("Binding", "Ivory", &line, 0.017);
            k.parts[b]["params"]["subdivisions"] = json!(6);
        }
    }
    let cx = -0.569;
    k.cyl("Soundhole", "Ebony", [cx, 0., 0.507], 0.304, 0.008);
    k.cyl("Shadow", "Rubber", [cx, 0., 0.515], 0.28, 0.006);
    for (r, m, t) in [
        (0.295, "Ivory", 0.009),
        (0.327, "Rosewood", 0.019),
        (0.357, "Ebony", 0.009),
        (0.375, "Ivory", 0.008),
    ] {
        k.ring(m, [cx, 0., 0.516], r, t);
    }
    for i in 0..44 {
        let a = i as f64 * TAU / 44.;
        k.cyl(
            "Inlay",
            "Gold",
            [cx + 0.328 * a.cos(), 0.328 * a.sin(), 0.529],
            0.012,
            0.006,
        )
    }
    k.block(
        "Heel",
        "Rosewood",
        [0.496, 0., 0.174],
        [0.254, 0.286, 0.316],
    );
    k.block(
        "Neck",
        "Rosewood",
        [1.416, 0., 0.353],
        [2.193, 0.274, 0.155],
    );
    k.block(
        "Fretboard",
        "Ebony",
        [1.179, 0., 0.507],
        [2.643, 0.285, 0.057],
    );
    for d in [-1., 1.] {
        k.wire(
            "Edge",
            "Ivory",
            &[[-0.134, d * 0.143, 0.546], [2.49, d * 0.143, 0.546]],
            0.006,
        )
    }
    k.block("Nut", "Ivory", [2.494, 0., 0.558], [0.049, 0.292, 0.054]);
    for n in 1..=19 {
        let x = 2.5 - 3.954 * (1. - 2f64.powf(-n as f64 / 12.));
        k.wire(
            "Fret",
            "Nickel",
            &[[x, -0.146, 0.569], [x, 0.146, 0.569]],
            0.008,
        );
        if [3, 5, 7, 9, 12, 15, 17].contains(&n) {
            k.cyl("Dot", "Ivory", [x + 0.055, 0., 0.565], 0.022, 0.008)
        }
    }
    shell(
        &mut k,
        "Head",
        "Rosewood",
        [2.921, 0., 0.458],
        [0.433, 0.206, 0.057],
        0.36,
    );
    k.block("Bridge", "Ebony", [-1.67, 0., 0.508], [0.249, 0.831, 0.081]);
    k.block(
        "Saddle",
        "Ivory",
        [-1.601, 0., 0.589],
        [0.045, 0.463, 0.036],
    );
    for d in [-1., 1.] {
        for i in 0..3 {
            let x = 2.7 + i as f64 * 0.235;
            k.cyl("Post", "Gold", [x, d * 0.138, 0.513], 0.036, 0.091);
            k.wire(
                "Peg",
                "Nickel",
                &[[x, d * 0.154, 0.451], [x, d * 0.282, 0.451]],
                0.018,
            );
            k.oval("Key", "Ivory", [x, d * 0.29, 0.451], [0.07, 0.038, 0.053]);
            let y = d * (0.5 + i as f64) * 0.073;
            k.bead("Pin", "Ivory", [-1.723, y, 0.589], 0.023);
            k.wire(
                "String",
                "Nickel",
                &[[-1.723, y, 0.607], [2.491, 0.614 * y, 0.616]],
                0.0048,
            );
            k.wire(
                "End",
                "Nickel",
                &[[2.491, 0.614 * y, 0.616], [x, d * 0.138, 0.593]],
                0.0048,
            )
        }
    }
    k.project(
        [0.076, 0.137, 0.157],
        0.448,
        vec![
            shot([-6.652, -8.056, 10.374], [0.119, 0., 0.226], 76.),
            shot([-2.334, -4.119, 5.769], [-0.904, 0., 0.511], 70.),
        ],
    )
}
