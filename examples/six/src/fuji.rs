use super::*;

// Layered paper and a turned lacquer landscape. One shared edge joins snow to rock.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    for (n, c) in [
        ("Ochre", [0.804, 0.154, 0.069]),
        ("Dark", [0.275, 0.027, 0.025]),
        ("Lake", [0.018, 0.204, 0.301]),
        ("Forest", [0.006, 0.094, 0.084]),
        ("Moss", [0.063, 0.26, 0.194]),
        ("Sky", [0.066, 0.28, 0.411]),
        ("Moon", [1., 0.443, 0.072]),
        ("Fog", [0.929, 0.768, 0.521]),
    ] {
        k.mat(n, c, 0.032, 0.488)
    }
    k.turned(
        "Plinth",
        "Ink",
        O,
        &[[0., 2.452], [0.075, 2.596], [0.261, 2.596], [0.315, 2.542]],
        160,
    );
    k.ring("Gold", [0., 0., 0.14], 2.596, 0.023);
    k.cyl("Lake", "Lake", [0., 0., 0.31], 2.545, 0.072);
    k.ring("Gold", [0., 0., 0.373], 2.544, 0.014);
    let axis = [0.321, 0.556];
    for (j, (low, high, m)) in [
        (0., 0.128, "Forest"),
        (0.128, 0.227, "Dark"),
        (0.227, 0.392, "Ochre"),
        (0.392, 0.765, "Ochre"),
        (0.765, 1., "Porcelain"),
    ]
    .iter()
    .enumerate()
    {
        let grid: Vec<Vec<P>> = grad(7)
            .map(|v| {
                grad(144)
                    .map(|u| {
                        let a = TAU * u;
                        let border = |q: f64| {
                            if (q - 0.765).abs() < 0.001 {
                                q + 0.036 * (a * 8.).sin()
                                    - 0.115 * ((a * 5. + 0.721).cos().max(0.)).powi(8)
                                    + 0.025 * (a * 18.).sin()
                            } else {
                                q
                            }
                        };
                        let h = border(*low) * (1. - v) + border(*high) * v;
                        let r = 0.346
                            + 1.81 * (1. - h).powf(1.518)
                            + 0.097
                                * ((a * 15. + h).sin() + 0.51 * (a * 27.).sin())
                                * (1. - 0.764 * h);
                        [
                            axis[0] + r * a.cos(),
                            axis[1] + 0.701 * r * a.sin(),
                            0.385 + 2.421 * h + 0.032 * (a * 6.).sin() * h,
                        ]
                    })
                    .collect()
            })
            .collect();
        k.add("Slope", m, "surface", O, json!({"grid":grid}));
        if j == 4 {
            k.cyl("Peak", "Porcelain", [axis[0], axis[1], 2.751], 0.327, 0.054)
        }
    }
    face(&mut k, "Moon", [-0.889, 1.415, 2.529], 0.832, 0.083);
    for (x, y, z, w) in [
        (-1.605, 0.603, 2.431, 0.89),
        (-1.022, 0.596, 2.235, 0.911),
        (1.471, 0.284, 2.041, 0.783),
        (1.124, 0.354, 1.927, 1.089),
        (-0.957, -0.531, 1.496, 0.675),
    ] {
        k.oval("Cloud", "Fog", [x, y, z], [w, 0.064, 0.037]);
        k.oval(
            "Cloud",
            "Ivory",
            [x - 0.171, y, z + 0.063],
            [w * 0.523, 0.078, 0.062],
        );
    }
    for i in 0..42 {
        let x = (noise(i) - 0.5) * 4.68;
        let y = -1.033 - 1.476 * noise(i + 472);
        if x.hypot(y) < 2.263 {
            k.oval(
                "Foam",
                if i % 3 == 0 { "Ivory" } else { "Sky" },
                [x, y, 0.391],
                [0.061 + 0.168 * noise(i + 6), 0.009, 0.006],
            )
        }
    }
    for d in [-1., 1.] {
        for i in 0..19 {
            let x = d * (0.951 + 0.986 * noise(i + 13));
            let y = -0.388 + 0.864 * noise(i + 734);
            let h = 0.245 + noise(i + 9) * 0.515;
            k.oval(
                "Foothill",
                if i % 2 == 0 { "Forest" } else { "Moss" },
                [x, y, 0.385],
                [0.449, 0.613, h * 0.719],
            );
            if i % 3 == 1 {
                k.cyl("Trunk", "Ink", [x, y, 0.398], 0.023, h);
                for j in 0..3 {
                    let r = 0.191 - j as f64 * 0.033;
                    k.turned(
                        "Pine",
                        "Forest",
                        [x, y, 0.395 + h * 0.611 + j as f64 * 0.118],
                        &[[0., r], [0.315, 0.009]],
                        12,
                    )
                }
            }
        }
    }
    let x = -0.437;
    let y = -1.667;
    for d in [-1., 1.] {
        let px = x + d * 0.543;
        k.wire(
            "Gate",
            "Red",
            &[[px, y, 0.359], [x + d * 0.482, y, 1.521]],
            0.067,
        );
        k.cyl("Base", "Ink", [px, y, 0.381], 0.092, 0.192);
        for j in 0..6 {
            k.oval(
                "Reflection",
                "Red",
                [
                    px + noise(j) * 0.061 - 0.034,
                    y - 0.068 - j as f64 * 0.073,
                    0.391,
                ],
                [0.064 - 0.006 * j as f64, 0.008, 0.004],
            );
        }
    }
    k.block("Lintel", "Red", [x, y, 1.154], [1.402, 0.096, 0.099]);
    k.block(
        "Plaque",
        "Gold",
        [x, y - 0.061, 1.214],
        [0.156, 0.074, 0.259],
    );
    for (z, m, r) in [(1.406, "Red", 0.068), (1.501, "Ink", 0.059)] {
        k.wire(
            "Roof",
            m,
            &[
                [x - 0.887, y, z + 0.094],
                [x - 0.48, y, z],
                [x, y, z],
                [x + 0.48, y, z],
                [x + 0.887, y, z + 0.094],
            ],
            r,
        );
    }
    let mut job = k.project(
        [0.276, 0.426, 0.462],
        0.445,
        vec![
            shot([1.22, -10.413, 4.644], [0., 0., 1.308], 57.),
            shot([-4.096, -9.11, 6.92], [0., 0., 1.168], 54.),
        ],
    );
    job["art"]["materials"] = json!({"Lake":{"ripples":true,"uv_scale":2.8}});
    job["art"]["pbr"] = json!({"Ochre":{"tile_m":1.615,"generate":{"color":[0.854,0.354,0.206],"finish":"stoneware","cells":22,"seed":5,"variation":0.284,"relief":0.012,"pores":0.046,"roughness":0.773,"size":[256,256]}}});
    job
}
