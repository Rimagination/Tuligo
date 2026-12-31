use super::*;
// An off-centre calendar, sun pointer and moon phase disc on a desk clock.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Enamel", [0.009, 0.077, 0.197], 0.403, 0.201);
    k.mat("Brass", [0.917, 0.496, 0.139], 0.881, 0.259);
    k.mat("Steel", [0.541, 0.66, 0.805], 0.803, 0.287);
    k.mat("Night", [0.012, 0.018, 0.056], 0.378, 0.243);
    k.turned(
        "Case",
        "Ink",
        O,
        &[[0., 1.835], [0.051, 1.929], [0.423, 1.94], [0.49, 1.902]],
        152,
    );
    for (r, z, t) in [
        (1.912, 0.064, 0.041),
        (1.924, 0.32, 0.039),
        (1.893, 0.481, 0.058),
        (1.754, 0.524, 0.014),
        (1.467, 0.527, 0.023),
        (1.426, 0.524, 0.009),
        (1.129, 0.532, 0.014),
    ] {
        k.ring("Brass", [0., 0., z], r, t)
    }
    for i in 0..128 {
        let a = TAU * i as f64 / 128.;
        k.wire(
            "Knurl",
            "Brass",
            &[polar(1.94, a, 0.119), polar(1.94, a, 0.282)],
            0.016,
        )
    }
    k.cyl("Chapter", "Night", [0., 0., 0.489], 1.851, 0.027);
    k.cyl("Disk", "Enamel", [0., 0., 0.518], 1.397, 0.012);
    k.cyl("Sky", "Night", [0., 0., 0.531], 1.113, 0.009);
    for i in 0..72 {
        let a = TAU * i as f64 / 72.;
        let major = i % 6 == 0;
        k.wire(
            "Index",
            if major { "Gold" } else { "Ivory" },
            &[
                polar(if major { 1.51 } else { 1.656 }, a, 0.541),
                polar(1.724, a, 0.541),
            ],
            if major { 0.026 } else { 0.009 },
        );
        if major {
            let p = polar(1.269, a, 0.537);
            k.ring("Gold", p, 0.119, 0.01);
            k.cyl(
                "Month",
                ["Lagoon", "Red", "Gold", "Enamel"][(i / 6) % 4],
                p,
                0.095,
                0.019,
            );
            let t = i as f64 / 12.;
            for j in 0..4 {
                let b = t + PI * 0.5 * j as f64;
                k.wire(
                    "Rose",
                    "Ivory",
                    &[
                        [p[0], p[1], 0.561],
                        [p[0] + 0.068 * b.cos(), p[1] + 0.068 * b.sin(), 0.561],
                    ],
                    0.01,
                );
            }
            let q = polar(1.557, a + PI / 12., 0.53);
            k.cyl("Hour", "Brass", q, 0.046, 0.02);
        }
    }
    for i in 0..73 {
        let p = polar(1.045 * noise(i + 69).sqrt(), 2.39996 * i as f64, 0.549);
        k.bead("Star", "Ivory", p, 0.006 + 0.014 * noise(i + 59))
    }
    for (x, y, r) in [
        (-0.236, 0.106, 0.815),
        (0.043, -0.249, 0.743),
        (0.202, 0.13, 0.698),
        (0., 0., 1.047),
    ] {
        k.ring("Gold", [x, y, 0.566], r, 0.011)
    }
    k.cyl("Orbit", "Lagoon", [-0.261, 0.129, 0.562], 0.489, 0.018);
    for i in 0..3 {
        k.ring(
            "Gold",
            [-0.261, 0.129, 0.581],
            0.482 - 0.107 * i as f64,
            0.009,
        )
    }
    k.wire(
        "SunArm",
        "Brass",
        &[[-0.486, -0.299, 0.663], [1.258, 0.786, 0.663]],
        0.034,
    );
    k.wire(
        "LunarArm",
        "Steel",
        &[[0.401, -0.253, 0.621], [-1.169, 0.714, 0.621]],
        0.029,
    );
    let sun = [0.737, 0.462, 0.708];
    for i in 0..16 {
        let a = i as f64 * PI / 8.;
        let r = if i % 2 == 0 { 0.332 } else { 0.257 };
        let q = |s: f64| [sun[0] + s * a.cos(), sun[1] + s * a.sin(), 0.707];
        k.wire("Ray", "Gold", &[q(0.118), q(r)], 0.017);
    }
    k.oval("Sun", "Gold", sun, [0.191, 0.191, 0.106]);
    k.ring("Brass", sun, 0.187, 0.021);
    k.bead("Moon", "Steel", [-0.782, 0.481, 0.721], 0.153);
    k.bead("Shadow", "Night", [-0.717, 0.49, 0.756], 0.138);
    k.cyl("Pivot", "Gold", [0., 0., 0.56], 0.109, 0.197);
    k.bead("Cabochon", "Red", [0., 0., 0.753], 0.065);
    // Arching arcs of the lower calendar.
    for i in 0..26 {
        let a = PI * (1.148 + i as f64 * 0.028);
        k.wire(
            "Calendar",
            "Gold",
            &[
                polar(0.671, a, 0.597),
                polar(if i % 5 == 0 { 0.915 } else { 0.818 }, a, 0.597),
            ],
            0.012,
        );
    }
    k.wire(
        "Pointer",
        "Red",
        &[[0., 0., 0.696], [0.24, -0.951, 0.696]],
        0.021,
    );
    let mut job = k.project(
        [0.016, 0.021, 0.034],
        0.443,
        vec![
            shot([-1.193, -6.584, 8.526], [0., 0., 0.31], 60.),
            shot([1.051, -3.378, 4.479], [0.084, 0.28, 0.543], 64.),
        ],
    );
    job["art"]["materials"] = json!({"Enamel":{"coat_f0":0.087,"coat_roughness":0.061}});
    job
}
