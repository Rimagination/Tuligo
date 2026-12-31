use super::*;

// Exploded illustration of a timepiece, without mechanical constraints.
fn gear(k: &mut Kit, p: P, r: f64, n: i32, m: &str) {
    let [x, y, z] = p;
    k.ring(m, p, r * 0.868, r * 0.102);
    k.cyl("Hub", m, [x, y, z - 0.035], r * 0.282, 0.078);
    for i in 0..n {
        let a = TAU * i as f64 / n as f64;
        let q = |d: f64| [x + d * r * a.cos(), y + d * r * a.sin(), z];
        k.add(
            "Tooth",
            m,
            "beam",
            O,
            json!({"a":q(0.93),"b":q(1.057),"width":r*2.995/n as f64,"depth":r*0.147}),
        );
        if i % (n / 6) == 0 {
            k.add(
                "Spoke",
                m,
                "beam",
                O,
                json!({"a":q(0.205),"b":q(0.873),"width":r*0.126,"depth":0.035}),
            );
        }
    }
    k.cyl("Pin", "Steel", [x, y, z + 0.01], r * 0.119, 0.089);
    k.cyl("Jewel", "Ruby", [x, y, z + 0.1], r * 0.082, 0.025);
}
pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    k.mat("Steel", [0.444, 0.509, 0.578], 0.899, 0.229);
    k.mat("Platinum", [0.771, 0.806, 0.881], 0.855, 0.191);
    k.mat("Ruby", [0.71, 0.002, 0.029], 0.315, 0.184);
    k.mat("Dial", [0.011, 0.064, 0.153], 0.448, 0.277);
    k.mat("Brass", [0.871, 0.447, 0.084], 0.715, 0.265);
    for (x, z) in [(-1.35, 0.), (1.35, 2.321)] {
        k.turned(
            "Case",
            "Steel",
            [x, 0., z],
            &[
                [0., 1.11],
                [0.045, 1.186],
                [0.093, 1.213],
                [0.226, 1.213],
                [0.293, 1.155],
            ],
            144,
        );
        for (h, t) in [(0.061, 0.021), (0.234, 0.025)] {
            k.ring("Gold", [x, 0., z + h], 1.191, t)
        }
        k.cyl("Inset", "Ink", [x, 0., z + 0.291], 1.101, 0.015);
        k.ring("Platinum", [x, 0., z + 0.313], 1.098, 0.046);
    }
    for j in 0..2 {
        let x = -1.35 + 1.35 * j as f64;
        let z = 0.372 + 1.13 * j as f64;
        if j == 1 {
            k.ring("Brass", [x, 0., z - 0.041], 1.066, 0.062);
            k.ring("Steel", [x, 0., z - 0.048], 1.155, 0.027);
            for a in [0., 2.46, 4.8] {
                let p = polar(1.056, a, z - 0.133);
                k.cyl("Pillar", "Steel", p, 0.071, 0.194)
            }
        }
        if j == 1 {
            let spiral: Vec<_> = grad(424)
                .map(|u| polar(0.08 + 0.676 * u, TAU * 8. * u, z + 0.049))
                .collect();
            k.wire("Spring", "Platinum", &spiral, 0.016);
            k.ring("Gold", [0., 0., z + 0.041], 0.789, 0.041);
            for i in 0..3 {
                let a = i as f64 * TAU / 3. + PI / 6.;
                k.add("Bridge","Brass","beam",O,json!({"a":[0.,0.,z+0.117],"b":polar(1.078,a,z+0.117),"width":0.118,"depth":0.056}));
                k.cyl("Screw", "Steel", polar(1.068, a, z - 0.04), 0.071, 0.217);
                k.cyl("Bolt", "Ruby", polar(1.068, a, z + 0.177), 0.041, 0.014);
            }
            k.cyl("Balance", "Gold", [0., 0., z - 0.09], 0.142, 0.253);
            k.cyl("Jewel", "Ruby", [0., 0., z + 0.151], 0.081, 0.04);
            continue;
        }
        gear(&mut k, [x - 0.371, 0.29, z], 0.52, 36, "Brass");
        gear(&mut k, [x + 0.452, 0.384, z + 0.015], 0.303, 24, "Platinum");
        gear(&mut k, [x + 0.372, -0.377, z + 0.017], 0.458, 30, "Gold");
        gear(&mut k, [x - 0.415, -0.511, z + 0.041], 0.272, 18, "Steel");
        for i in 0..7 {
            let a = i as f64 * TAU / 7.;
            let p = [x + 0.983 * a.cos(), 0.983 * a.sin(), z - 0.068];
            k.cyl("Screw", "Platinum", p, 0.049, 0.113);
            k.cyl("Slot", "Ink", [p[0], p[1], p[2] + 0.11], 0.024, 0.008);
        }
    }
    let x = 1.35;
    let z = 2.633;
    k.cyl("Face", "Dial", [x, 0., z], 1.056, 0.035);
    k.ring("Gold", [x, 0., z + 0.032], 1.025, 0.014);
    k.ring("Gold", [x, 0., z + 0.036], 0.772, 0.006);
    for i in 0..60 {
        let a = i as f64 * TAU / 60.;
        let big = i % 5 == 0;
        let p = |r: f64| [x + r * a.cos(), r * a.sin(), z + 0.05];
        k.add("Index",if big{"Gold"}else{"Porcelain"},"beam",O,json!({"a":p(if big{0.802}else{0.926}),"b":p(0.988),"width":if big{0.054}else{0.014},"depth":0.025}));
    }
    k.cyl("Subdial", "Ink", [x, -0.443, z + 0.04], 0.238, 0.01);
    k.ring("Gold", [x, -0.443, z + 0.051], 0.232, 0.016);
    for i in 0..20 {
        let a = i as f64 * PI * 0.1;
        k.bead(
            "Seconds",
            "Ivory",
            [x + 0.186 * a.cos(), -0.443 + 0.186 * a.sin(), z + 0.056],
            0.012,
        )
    }
    k.wire(
        "SmallHand",
        "Red",
        &[[x, -0.443, z + 0.063], [x + 0.118, -0.354, z + 0.063]],
        0.011,
    );
    for (a, r, t, h, m) in [
        (2.618f64, 0.597, 0.076, 0.087, "Gold"),
        (0.59, 0.819, 0.058, 0.127, "Ivory"),
        (-0.82, 0.876, 0.014, 0.16, "Red"),
    ] {
        k.add("Hand",m,"beam",O,json!({"a":[x-0.15*a.cos(),-0.15*a.sin(),z+h],"b":[x+r*a.cos(),r*a.sin(),z+h],"width":t,"depth":0.024}))
    }
    k.cyl("Pivot", "Gold", [x, 0., z + 0.061], 0.075, 0.139);
    k.wire(
        "Crown",
        "Gold",
        &[[x + 1.173, 0., z - 0.169], [x + 1.421, 0., z - 0.169]],
        0.131,
    );
    for i in 0..7 {
        k.wire(
            "Knurl",
            "Steel",
            &[
                [x + 1.24 + i as f64 * 0.026, 0., z - 0.169],
                [x + 1.253 + i as f64 * 0.026, 0., z - 0.169],
            ],
            0.14,
        )
    }
    k.project(
        [0.024, 0.046, 0.083],
        0.46,
        vec![
            shot([0.561, -9.52, 9.61], [0., 0., 1.318], 66.),
            shot([-3.97, -5.187, 8.124], [-0.79, 0., 0.904], 75.),
        ],
    )
}
