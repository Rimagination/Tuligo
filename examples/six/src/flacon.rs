use super::*;

// Fluted ceramic perfume flacon, neck and faceted stopper.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Celadon", [0.012, 0.29, 0.27], 0.04, 0.154);
    k.mat("Obsidian", [0.018, 0.011, 0.027], 0.27, 0.13);
    let sections = [
        (0., 0.714, 0.),
        (0.095, 0.744, 0.),
        (0.178, 0.834, 0.018),
        (0.391, 0.915, 0.035),
        (0.859, 0.923, 0.038),
        (1.163, 0.835, 0.032),
        (1.322, 0.67, 0.024),
        (1.438, 0.447, 0.015),
        (1.51, 0.296, 0.),
        (1.591, 0.262, 0.),
    ];
    let grid = sections
        .iter()
        .map(|&(z, r, b)| {
            grad(192)
                .map(|u| polar(r + b * (TAU * 32. * u).cos(), TAU * u, z))
                .collect()
        })
        .collect();
    k.sheet("Bottle", "Celadon", grid, 0.009, 3);
    k.cyl("Base", "Celadon", O, 0.716, 0.076);
    k.ring("Gold", [0., 0., 0.062], 0.74, 0.021);

    k.cyl("Band", "Gold", [0., 0., 1.548], 0.29, 0.31);
    for z in [1.586, 1.725, 1.823] {
        k.ring("Gold", [0., 0., z], 0.291, 0.023)
    }
    k.cyl("Velvet", "Ink", [0., 0., 1.617], 0.294, 0.084);
    k.turned(
        "Stopper",
        "Obsidian",
        [0., 0., 1.858],
        &[[0., 0.145], [0.245, 0.51], [0.343, 0.511], [0.481, 0.342]],
        10,
    );
    k.ring("Gold", [0., 0., 1.876], 0.19, 0.026);
    face(&mut k, "Gold", [0., -0.903, 0.826], 0.282, 0.082);
    face(&mut k, "Ivory", [0., -0.982, 0.826], 0.249, 0.015);
    trim(&mut k, "Gold", [0., -1., 0.826], 0.231, 0.007);
    for i in 0..12 {
        let a = TAU * i as f64 / 12.;
        let r = if i % 3 == 0 { 0.195 } else { 0.13 };
        k.wire(
            "Sunburst",
            "Gold",
            &[
                [0.05 * a.cos(), -1.004, 0.826 + 0.05 * a.sin()],
                [r * a.cos(), -1.004, 0.826 + r * a.sin()],
            ],
            0.012,
        );
    }
    face(&mut k, "Gold", [0., -0.995, 0.826], 0.041, 0.013);
    k.project(
        [0.702, 0.506, 0.377],
        0.388,
        vec![
            shot([1.965, -6.441, 3.281], [0., 0., 1.114], 59.),
            shot([-2.762, -4.394, 2.518], [0., -0.43, 0.874], 75.),
        ],
    )
}
