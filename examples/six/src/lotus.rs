use super::*;

// Turn the foot and continue around the lip into the interior.
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Ru", [0.218, 0.505, 0.521], 0.012, 0.22);
    let petals = 12.;
    let profile = [
        (0.012, 0.018, 0.),
        (0.407, 0.018, 0.),
        (0.467, 0.027, 0.),
        (0.495, 0.077, 0.),
        (0.492, 0.152, 0.),
        (0.574, 0.194, 0.014),
        (0.792, 0.305, 0.042),
        (1.013, 0.485, 0.063),
        (1.171, 0.714, 0.071),
        (1.283, 0.972, 0.079),
        (1.324, 1.109, 0.084),
        (1.32, 1.129, 0.084),
        (1.307, 1.133, 0.084),
        (1.292, 1.119, 0.084),
        (1.247, 0.981, 0.078),
        (1.132, 0.73, 0.07),
        (0.973, 0.513, 0.061),
        (0.767, 0.358, 0.04),
        (0.519, 0.269, 0.015),
        (0.291, 0.239, 0.003),
        (0.01, 0.234, 0.),
    ];
    let grid = profile
        .iter()
        .map(|&(radius, h, amplitude)| {
            grad(144)
                .map(|u| {
                    let a = u * TAU;
                    let petal = (0.5 + 0.5 * (petals * a).cos()).powf(1.9);
                    polar(
                        radius - amplitude * petal,
                        a,
                        h - 0.074 * petal * ((h - 0.755f64) / 0.377).clamp(0., 1.).powi(2),
                    )
                })
                .collect()
        })
        .collect();
    k.sheet("Lotus", "Ru", grid, 0.003, 3);
    k.cyl("Heart", "Ru", [0., 0., 0.02], 0.017, 0.214);
    k.turned(
        "Foot",
        "Ru",
        O,
        &[[0., 0.501], [0.032, 0.502], [0.124, 0.464], [0.17, 0.496]],
        144,
    );
    k.ring("Gold", [0., 0., 0.03], 0.501, 0.006);
    let mut job = k.project(
        [0.032, 0.048, 0.072],
        0.509,
        vec![
            shot([2.176, -5.32, 3.164], [0., 0., 0.62], 65.),
            shot([0.12, -2.56, 6.32], [0., 0., 0.612], 50.),
        ],
    );
    for v in job["views"].as_array_mut().unwrap() {
        v["spp"] = json!(384);
    }
    job["art"]["pbr"] = json!({"Ru":{"tile_m":1.53,"generate":{"size":[512,512],"finish":"glaze","seed":27,"cells":10,"color":[0.503,0.747,0.748],"roughness":0.206,"variation":0.065,"pores":0.022,"relief":0.0009}}});
    job["art"]["materials"] = json!({"Ru":{"coat_f0":0.067,"coat_roughness":0.093}});
    job
}
