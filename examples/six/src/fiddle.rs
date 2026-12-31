use super::*;
// Long-waisted violin with a crowned soundboard, purfling and a hand-drawn scroll.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Amber", [0.453, 0.099, 0.018], 0.027, 0.317);
    k.mat("Maple", [0.238, 0.044, 0.014], 0.026, 0.309);
    k.mat("Ebony", [0.016, 0.009, 0.007], 0.08, 0.291);
    k.mat("String", [0.713, 0.666, 0.544], 0.803, 0.233);
    let outline = [
        (-2.65, 0.014),
        (-2.635, 0.209),
        (-2.566, 0.463),
        (-2.416, 0.704),
        (-2.183, 0.866),
        (-1.928, 0.898),
        (-1.613, 0.83),
        (-1.423, 0.706),
        (-1.297, 0.686),
        (-1.261, 0.733),
        (-1.201, 0.562),
        (-1.038, 0.455),
        (-0.853, 0.428),
        (-0.696, 0.478),
        (-0.617, 0.621),
        (-0.566, 0.592),
        (-0.438, 0.604),
        (-0.232, 0.707),
        (0.036, 0.743),
        (0.287, 0.678),
        (0.479, 0.51),
        (0.597, 0.284),
        (0.632, 0.009),
    ];
    let edge = |z: f64, d: f64, scale: f64| {
        outline
            .iter()
            .map(|&(x, r)| [(x + 1.) * scale - 1., d * r * scale, z])
            .collect::<Vec<_>>()
    };
    for d in [-1., 1.] {
        k.sheet(
            "Rib",
            "Maple",
            vec![edge(0.041, d, 0.985), edge(0.327, d, 0.985)],
            0.015,
            5,
        );
        for (z, m, t, sc) in [
            (0.023, "Amber", 0.018, 1.),
            (0.347, "Amber", 0.019, 1.),
            (0.365, "Ebony", 0.009, 0.957),
            (0.359, "Maple", 0.006, 0.978),
        ] {
            let id = k.parts.len();
            k.wire("Binding", m, &edge(z, d, sc), t);
            k.parts[id]["params"]["subdivisions"] = json!(5)
        }
    }
    let crown = |x: f64, q: f64| 0.344 + 0.131 * (1. - q * q) * (1. - ((x + 1.) / 1.666).powi(2));
    for (top, material) in [(true, "Amber"), (false, "Maple")] {
        let grid = outline
            .iter()
            .map(|&(x, r)| {
                grad(10)
                    .map(|v| {
                        [
                            x,
                            (v * 2. - 1.) * r,
                            if top { crown(x, v * 2. - 1.) } else { 0.027 },
                        ]
                    })
                    .collect()
            })
            .collect();
        k.sheet("Board", material, grid, 0.02, 4);
    }
    for d in [-1., 1.] {
        let line: Vec<_> = [
            (-1.438, 0.427, 0.721),
            (-1.466, 0.368, 0.73),
            (-1.394, 0.33, 0.685),
            (-1.127, 0.298, 0.5),
            (-0.918, 0.259, 0.441),
            (-0.706, 0.214, 0.478),
            (-0.69, 0.162, 0.50),
            (-0.756, 0.143, 0.452),
        ]
        .iter()
        .map(|&(x, y, r)| [x, d * y, crown(x, y / r) + 0.007])
        .collect();
        k.wire("Fhole", "Ebony", &line, 0.019);
        for i in [0, 7] {
            k.oval("Eye", "Ebony", line[i], [0.04, 0.04, 0.029])
        }
        k.wire(
            "Nick",
            "Ebony",
            &[[-1.079, 0.241 * d, 0.444], [-1.086, 0.317 * d, 0.443]],
            0.009,
        );
    }
    // Neck, fingerboard, bridge, tailpiece, chin rest.
    k.block("Heel", "Maple", [0.61, 0., 0.141], [0.195, 0.241, 0.243]);
    k.wire(
        "Neck",
        "Amber",
        &[[0.48, 0., 0.29], [2.055, 0., 0.241]],
        0.115,
    );
    let panel = |x: f64, z: f64, r: f64| vec![[x, -r, z], [x, r, z]];
    k.sheet(
        "Fingerboard",
        "Ebony",
        vec![panel(-0.582, 0.631, 0.174), panel(2.019, 0.374, 0.106)],
        0.02,
        1,
    );
    k.sheet(
        "Tailpiece",
        "Ebony",
        vec![
            panel(-2.587, 0.402, 0.055),
            panel(-2.324, 0.51, 0.076),
            panel(-1.759, 0.556, 0.183),
        ],
        0.02,
        4,
    );
    k.oval(
        "Rest",
        "Ebony",
        [-2.303, -0.386, 0.455],
        [0.311, 0.352, 0.068],
    );
    for d in [-1., 1.] {
        k.block(
            "Foot",
            "Ivory",
            [-1.084, 0.123 * d, 0.453],
            [0.066, 0.078, 0.152],
        );
        k.block(
            "Clamp",
            "String",
            [-2.572, -0.301 + 0.122 * d, 0.022],
            [0.036, 0.036, 0.398],
        );
    }
    k.block(
        "Bridge",
        "Ivory",
        [-1.084, 0., 0.602],
        [0.052, 0.385, 0.107],
    );
    for i in 0..4 {
        let y = i as f64 - 0.5 * 3.;
        k.wire(
            "String",
            "String",
            &[[-1.936, y * 0.074, 0.57], [-1.084, y * 0.055, 0.715]],
            0.004,
        );
        k.wire(
            "String",
            "String",
            &[[-1.084, y * 0.055, 0.715], [2.014, y * 0.038, 0.402]],
            0.004,
        );
        k.bead("Adjuster", "Gold", [-1.936, y * 0.074, 0.57], 0.023);
    }
    k.block("Nut", "Ivory", [2.009, 0., 0.349], [0.047, 0.22, 0.053]);
    k.wire(
        "Pegbox",
        "Maple",
        &[[2.026, 0., 0.248], [2.427, 0., 0.161], [2.643, 0., 0.225]],
        0.116,
    );
    for i in 0..4 {
        let d = if i % 2 == 0 { 1. } else { -1. };
        let x = 2.102 + i as f64 * 0.153;
        k.wire(
            "Peg",
            "Ebony",
            &[[x, -d * 0.139, 0.228], [x, d * 0.224, 0.228]],
            0.025,
        );
        k.oval("Key", "Ebony", [x, d * 0.262, 0.228], [0.079, 0.059, 0.089]);
    }
    k.oval("Scroll", "Amber", [2.799, 0., 0.257], [0.202, 0.132, 0.216]);
    for d in [-1., 1.] {
        let path = grad(72)
            .map(|v| {
                let t = v * TAU * 1.66;
                let r = 0.176 * (1. - v) + 0.013;
                [2.799 + r * t.cos(), 0.12 * d, 0.256 + r * t.sin()]
            })
            .collect::<Vec<_>>();
        k.wire("Spiral", "Maple", &path, 0.023)
    }
    // Bow follows the diagonal alongside the instrument.
    k.wire(
        "Stick",
        "Maple",
        &[
            [-2.934, 1.482, 0.087],
            [0.422, 1.535, 0.082],
            [3.246, 1.488, 0.084],
        ],
        0.022,
    );
    k.block(
        "Frog",
        "Ebony",
        [-2.586, 1.426, 0.021],
        [0.363, 0.142, 0.098],
    );
    k.block("Tip", "Ivory", [3.229, 1.391, 0.052], [0.061, 0.195, 0.048]);
    k.wire(
        "Hair",
        "Ivory",
        &[[-2.586, 1.333, 0.07], [3.25, 1.333, 0.07]],
        0.012,
    );
    let mut job = k.project(
        [0.056, 0.095, 0.108],
        0.461,
        vec![
            shot([-6.137, -8.92, 11.746], [-0.185, 0.385, 0.228], 82.),
            shot([-2.359, -4.261, 5.782], [-1.154, 0., 0.394], 77.),
        ],
    );
    for (m, c) in [
        ("Amber", [0.717, 0.321, 0.088]),
        ("Maple", [0.517, 0.193, 0.059]),
    ] {
        job["art"]["pbr"][m] = json!({"tile_m":2.352,"generate":{"finish":"walnut","seed":9,"color":c,"cells":14,"roughness":0.378,"variation":0.354,"relief":0.003,"size":[512,512]}});
    }
    job["art"]["materials"] = json!({"Amber":{"coat_f0":0.059,"coat_roughness":0.145}});
    job
}
