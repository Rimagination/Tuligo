use super::*;

// Approximate proportions from the published overhead and courtyard views.
// Distances are in design metres. Ellipses change centre, axes and bearing up the facade.
#[derive(Clone, Copy)]
struct Wing {
    centre: [f64; 2],
    radii: [f64; 2],
    angle: f64,
    drift: [f64; 2],
    eye: [f64; 2],
    levels: i32,
}
const WINGS: [Wing; 4] = [
    Wing {
        centre: [-84., 32.],
        radii: [55., 36.],
        angle: 0.69,
        drift: [8., 2.],
        eye: [22., 14.],
        levels: 15,
    },
    Wing {
        centre: [59., 37.],
        radii: [81., 40.],
        angle: 0.135,
        drift: [-2., 2.],
        eye: [38., 18.],
        levels: 15,
    },
    Wing {
        centre: [-22., -51.],
        radii: [51., 34.],
        angle: 0.535,
        drift: [7., 4.],
        eye: [16., 10.],
        levels: 14,
    },
    Wing {
        centre: [79., -52.],
        radii: [39., 29.],
        angle: 0.995,
        drift: [3., 5.],
        eye: [18., 12.],
        levels: 15,
    },
];

fn mix(a: P, b: P, t: f64) -> P {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn shift(p: P, u: P, s: f64) -> P {
    std::array::from_fn(|i| p[i] + u[i] * s)
}
fn length(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn dir(a: P, b: P) -> P {
    let d = length(a, b);
    [(b[0] - a[0]) / d, (b[1] - a[1]) / d, 0.]
}
fn rounded(p: P) -> P {
    p.map(|x| (x * 1000.).round() / 1000.)
}
fn z_at(f: i32) -> f64 {
    if f == 0 {
        0.
    } else {
        5.8 + (f - 1) as f64 * 4.18
    }
}
fn panel(k: &mut Kit, label: &str, m: &str, rows: Vec<Vec<P>>) {
    let grid: Vec<Vec<_>> = rows
        .into_iter()
        .map(|row| row.into_iter().map(rounded).collect())
        .collect();
    k.add(label, m, "surface", O, json!({"grid":grid}));
}
fn bar(k: &mut Kit, m: &str, a: P, b: P, w: f64) {
    k.add(
        "Frame",
        m,
        "beam",
        O,
        json!({"a":rounded(a),"b":rounded(b),"width":w}),
    );
}

#[derive(Clone, Copy)]
struct Plan {
    c: P,
    rx: f64,
    ry: f64,
    phi: f64,
}
impl Plan {
    fn point(self, a: f64, r: f64, h: f64) -> P {
        let (s, t) = self.phi.sin_cos();
        let x = (self.rx + r) * a.cos();
        let y = (self.ry + r) * a.sin();
        [
            self.c[0] + x * t - y * s,
            self.c[1] + x * s + y * t,
            self.c[2] + h,
        ]
    }
    fn bearing(self, to: P) -> f64 {
        let a = (to[1] - self.c[1]).atan2(to[0] - self.c[0]) - self.phi;
        (a.sin() * self.rx).atan2(a.cos() * self.ry)
    }
    fn row(self, r: f64, h: f64) -> Vec<P> {
        grad(96).map(|u| self.point(u * TAU, r, h)).collect()
    }
}
impl Wing {
    fn plan(self, f: i32) -> Plan {
        let t = f as f64 / self.levels as f64;
        let size = 0.922 + 0.133 * (t * PI).sin() - 0.226 * t.powi(4);
        Plan {
            c: [
                self.centre[0] + t * self.drift[0],
                self.centre[1] + t * self.drift[1],
                z_at(f),
            ],
            rx: self.radii[0] * size,
            ry: self.radii[1] * (size - 0.049 * t),
            phi: self.angle + 0.058 * (t - 0.5),
        }
    }
}
fn shell_floor(k: &mut Kit, w: Wing, i: i32) {
    let a = w.plan(i);
    let b = w.plan(i + 1);
    let retail = i < 3;
    let setback = if retail { 3.43 } else { 1.42 };
    let band = if retail { 1.365 } else { 1.824 };
    let inset = -setback;
    let glass = if retail { "Lobby" } else { "Curtain" };
    panel(
        k,
        "Facade",
        glass,
        vec![a.row(inset, -0.05), b.row(inset, -band + 0.12)],
    );
    let bays = if a.rx > 55. { 144 } else { 96 };
    for n in 0..bays {
        let t = TAU * n as f64 / bays as f64;
        bar(
            k,
            if n % 4 == 0 { "Pewter" } else { "Gasket" },
            a.point(t, inset + 0.026, -0.03),
            b.point(t, inset + 0.026, -band + 0.09),
            if retail { 0.115 } else { 0.082 },
        );
    }
    if retail {
        let mid = |t: f64| {
            grad(96)
                .map(|u| {
                    mix(
                        a.point(TAU * u, inset + 0.087, 0.),
                        b.point(TAU * u, inset + 0.087, -band),
                        t,
                    )
                })
                .collect()
        };
        panel(k, "Transom", "Pewter", vec![mid(0.679), mid(0.702)]);
        if i == 0 {
            for j in 0..24 {
                let entry = TAU * j as f64 / 24.;
                let pos = |da: f64, z: f64| a.point(entry + da, inset + 0.58, z);
                let delta = 1.39 / a.ry;
                for side in [-1., 1.] {
                    bar(
                        k,
                        "Zinc",
                        pos(delta * side, 0.),
                        pos(delta * side, 3.24),
                        0.147,
                    )
                }
                bar(k, "Zinc", pos(-delta, 3.21), pos(delta, 3.21), 0.213);
                bar(k, "Pewter", pos(0., 0.), pos(0., 3.21), 0.101);
                bar(
                    k,
                    if j % 4 == 0 { "Copper" } else { "Zinc" },
                    pos(-delta * 0.664, 3.514),
                    pos(delta * 0.664, 3.514),
                    0.233,
                );
            }
        }
    }
    // Return the outer band into a recessed window line. The offset grows towards the podium.
    panel(
        k,
        "Soffit",
        "Shell",
        vec![b.row(inset - 0.59, -band), b.row(-0.23, -band)],
    );
    panel(
        k,
        "Fascia",
        "Shell",
        vec![
            b.row(-0.23, -band),
            b.row(0., -band + 0.167),
            b.row(0., -0.119),
            b.row(-0.126, 0.012),
        ],
    );
    panel(
        k,
        "Ledge",
        "Shell",
        vec![b.row(-0.126, 0.012), b.row(-setback - 0.76, 0.012)],
    );
    if i > 1 {
        panel(
            k,
            "ShadowJoint",
            "Pewter",
            vec![b.row(0.014, -0.208), b.row(0.014, -0.164)],
        );
    }
}
fn crown(k: &mut Kit, w: Wing) {
    let top = w.plan(w.levels);
    let eye = Plan {
        c: top.c,
        rx: w.eye[0],
        ry: w.eye[1],
        phi: top.phi,
    };
    let ring = |t: f64, dz: f64| {
        grad(96)
            .map(|u| {
                let a = TAU * u;
                let mut p = mix(top.point(a, -0.118, 0.), eye.point(a, 0., 0.), t);
                p[2] += 2.84 * (t * PI * 0.81).sin() + dz;
                p
            })
            .collect::<Vec<_>>()
    };
    panel(
        k,
        "Vault",
        "RoofGlass",
        grad(10).map(|t| ring(t, 0.)).collect(),
    );
    for i in 1..=14 {
        let t = i as f64 / 14.;
        panel(
            k,
            "CrownLouvre",
            "Shell",
            vec![ring(t - 0.037, 0.192), ring(t, 0.196), ring(t, 0.054)],
        );
    }
    for j in 0..96 {
        let t = TAU * j as f64 / 96.;
        let a = top.point(t, -0.15, 0.21);
        let b = eye.point(t, 0., 0.21);
        let path: Vec<_> = grad(8)
            .map(|u| {
                let mut p = mix(a, b, u);
                p[2] += 2.84 * (u * PI * 0.81).sin();
                rounded(p)
            })
            .collect();
        k.wire("Radial", "Shell", &path, 0.081);
    }
    panel(
        k,
        "SkylightReveal",
        "Shell",
        vec![
            eye.row(0., 1.762),
            eye.row(-0.54, 0.94),
            eye.row(-1.12, -1.27),
        ],
    );
    for i in 0..4 {
        let z = -1.26 - 2.791 * i as f64;
        panel(
            k,
            "InnerGlass",
            "Lobby",
            vec![eye.row(-1.11, z), eye.row(-1.11, z - 2.824)],
        );
        panel(
            k,
            "InnerRail",
            "Zinc",
            vec![eye.row(-1.32, z), eye.row(-1.32, z - 0.646)],
        );
    }
    let oculus = |f: f64, g: f64| {
        [
            eye.c[0] + f * (eye.rx - 1.) * eye.phi.cos() - g * (eye.ry - 1.) * eye.phi.sin(),
            eye.c[1] + f * (eye.rx - 1.) * eye.phi.sin() + g * (eye.ry - 1.) * eye.phi.cos(),
            top.c[2] - 12. + 1.91 * (1. - f * f - g * g),
        ]
    };
    panel(
        k,
        "Skylight",
        "Curtain",
        grad(5)
            .map(|v| {
                grad(72)
                    .map(|u| oculus((v + 0.001) * (TAU * u).cos(), (v + 0.001) * (TAU * u).sin()))
                    .collect()
            })
            .collect(),
    );
    for i in -8..=8 {
        let f = i as f64 / 9.;
        let span = (1. - f * f).sqrt();
        let path: Vec<_> = grad(8)
            .map(|u| rounded(oculus(f, span * (u * 2. - 1.))))
            .collect();
        k.wire("Rafter", "Pewter", &path, 0.118)
    }
}

// Align each end of a bridge to an ellipse tangent. The two sides are independent
// curves so the span can pinch in the middle and fan out at the landings.
fn join(k: &mut Kit, from: usize, to: usize, f: i32, opening: f64, bend: f64, enclosed: bool) {
    let a = WINGS[from].plan(f);
    let b = WINGS[to].plan(f);
    let along = dir(a.c, b.c);
    let across = [-along[1], along[0], 0.];
    let edge = |s: f64, u: f64, level: i32| {
        let a = WINGS[from].plan(level);
        let b = WINGS[to].plan(level);
        let start = a.bearing(b.c) + s * opening;
        let end = b.bearing(a.c) - s * opening;
        let p = a.point(start, 0., 0.);
        let q = b.point(end, 0., 0.);
        let tangent = |plan: Plan, angle: f64, d: f64| {
            dir(
                plan.point(angle - d * 0.001, 0., 0.),
                plan.point(angle + d * 0.001, 0., 0.),
            )
        };
        let h = length(p, q) * 0.415;
        let p1 = shift(p, tangent(a, start, -s), h);
        let q1 = shift(q, tangent(b, end, s), h);
        let point = mix(
            mix(mix(p, p1, u), mix(p1, q1, u), u),
            mix(mix(p1, q1, u), mix(q1, q, u), u),
            u,
        );
        let t = (PI * u).sin().powi(2);
        let mut r = shift(point, across, t * bend);
        r[2] += z_at(f) - z_at(level) + t * (0.33 + 1.199 * (TAU * u).sin()) + 0.018;
        r
    };
    let contact = |s: f64, u: f64| edge(s, u, f + 1);
    let line = |s: f64, offset: f64, h: f64| {
        grad(40)
            .map(|u| {
                let t = (h / 2.447).clamp(0., 1.);
                let mut point = shift(
                    mix(edge(s, u, f), contact(s, u), if enclosed { t } else { 0. }),
                    across,
                    s * offset,
                );
                point[2] += h;
                point
            })
            .collect::<Vec<_>>()
    };
    let full = |h: f64| vec![line(-1., 0., h), line(1., 0., h)];
    panel(k, "Undercroft", "Shell", full(-1.742));
    panel(k, "Walk", "Shell", full(0.006));
    for d in [-1., 1.] {
        panel(
            k,
            "Ribbon",
            "Shell",
            vec![
                line(d, -0.091, -1.742),
                line(d, 0., -1.567),
                line(d, 0., -0.119),
                line(d, -0.09, 0.01),
            ],
        );
        let high = if enclosed { 2.524 } else { 1.121 };
        let offset = if enclosed { -1.192 } else { -0.268 };
        panel(
            k,
            "Gallery",
            if enclosed { "Curtain" } else { "RailGlass" },
            vec![line(d, offset, -0.07), line(d, offset, high)],
        );
        let sill = line(d, offset, high);
        k.wire("Rail", "Pewter", &sill, 0.074);
        for p in sill {
            bar(k, "Gasket", [p[0], p[1], p[2] - high], p, 0.084);
        }
    }
    if enclosed {
        panel(k, "Ceiling", "Shell", full(2.447));
        for s in [-1., 1.] {
            panel(
                k,
                "Brow",
                "Shell",
                vec![
                    line(s, -0.09, 2.448),
                    line(s, 0.021, 2.571),
                    line(s, 0.021, 4.019),
                    line(s, -0.09, 4.186),
                ],
            );
        }
        panel(k, "Deck", "Shell", full(4.182));
        if f == 14 {
            // Carry the roof lattice over the uppermost saddle between the east courts.
            let dome = |u: f64, v: f64| {
                let r = (PI * u).sin();
                let mut p = mix(contact(-1., u), contact(1., u), v);
                p[2] += 4.221 + (1.45 + 0.834 * r) * (PI * v).sin();
                p
            };
            let rail = |v: f64| grad(48).map(|u| dome(u, v)).collect::<Vec<_>>();
            panel(k, "Clerestory", "RoofGlass", grad(24).map(rail).collect());
            for i in 0..=28 {
                let v = i as f64 / 29.;
                panel(
                    k,
                    "Slat",
                    "Shell",
                    vec![rail(v), rail(v + 0.014)]
                        .into_iter()
                        .map(|row| {
                            row.into_iter()
                                .map(|p| shift(p, [0., 0., 1.], 0.1))
                                .collect()
                        })
                        .collect(),
                );
            }
            for i in 1..24 {
                let u = i as f64 / 24.;
                let path: Vec<_> = grad(24)
                    .map(|v| shift(dome(u, v), [0., 0., 1.], 0.1))
                    .collect();
                k.wire("Lintel", "Zinc", &path, 0.068)
            }
        } else if f >= 10 && (to != 3 || from == 2) {
            // Leaf-shaped planted roof beds between two oculi.
            for side in [-1., 1.] {
                let grid = grad(20)
                    .map(|u| {
                        let t = 0.21 + 0.58 * u;
                        let width = 0.012 + 0.219 * (u * PI).sin().powf(1.34);
                        let p = contact(side, t);
                        let q = contact(-side, t);
                        let v = |a: f64| {
                            let mut r = mix(p, q, a);
                            r[2] += 4.291;
                            r
                        };
                        vec![v(0.25 - width), v(0.25 + width)]
                    })
                    .collect();
                panel(k, "SkyGarden", "Hedge", grid)
            }
        }
    }
}
fn connect(k: &mut Kit) {
    for (a, b, f, width, bend, closed) in [
        (0, 1, 2, 0.71, 3., false),
        (0, 1, 5, 0.755, 2., true),
        (0, 1, 11, 0.633, -3., true),
        (0, 2, 2, 0.482, -2.8, false),
        (0, 2, 5, 0.71, 2.3, true),
        (2, 3, 2, 0.764, -2., false),
        (2, 3, 5, 0.787, -5., true),
        (2, 3, 12, 0.621, 1., true),
        (1, 3, 2, 0.612, 1., false),
        (1, 3, 5, 0.733, 2., true),
        (1, 3, 10, 0.74, 3., true),
        (1, 3, 14, 0.752, 3., true),
        (1, 2, 2, 0.435, -1., false),
        (1, 2, 7, 0.457, 1., true),
    ] {
        join(k, a, b, f, width, bend, closed)
    }
}

// Choose a fixed mesh for all five views, with the finest sprays by the plaza camera.
const PLAZA_EYE: P = [-81., -66., 1.86];
fn tree(k: &mut Kit, p: P, s: f64, i: i32) {
    let seed = (i as u32 as u64)
        ^ ((p[0] * 100.).round() as i64 as u64).rotate_left(22)
        ^ ((p[1] * 100.).round() as i64 as u64).rotate_left(40);
    let seed = (seed ^ (seed >> 32)) as u32;
    let detail = if length(p, PLAZA_EYE) < 47. {
        "near"
    } else if p[0].abs() < 160. && p[1].abs() < 130. {
        "mid"
    } else {
        "far"
    };
    let species = if p[2] > 0. && i.rem_euclid(3) == 0 {
        "maple"
    } else if p[0].abs() > 180. {
        "ginkgo"
    } else {
        "plane"
    };
    let width = if species == "ginkgo" { 4.15 } else { 5.83 };
    k.add(
        "Tree",
        "Bark",
        "tree",
        p,
        json!({
            "seed":seed,"species":species,"season":"summer","detail":detail,
            "height":7.27*s,"crown_width":width*s
        }),
    );
}
fn island(k: &mut Kit, x: f64, y: f64, r: f64, angle: f64) {
    let p = Plan {
        c: [x, y, 0.],
        rx: r,
        ry: r * 0.31,
        phi: angle,
    };
    let edge = |a, h| p.row(a, h);
    panel(
        k,
        "Seat",
        "Shell",
        vec![
            edge(0.21, 0.),
            edge(0.21, 0.371),
            edge(0.14, 0.45),
            edge(-0.44, 0.45),
        ],
    );
    panel(
        k,
        "Grass",
        "Lawn",
        vec![
            edge(-0.43, 0.445),
            Plan {
                rx: 0.03,
                ry: 0.02,
                ..p
            }
            .row(0., 0.6),
        ],
    );
    for i in -1..=1 {
        let c = p.point(0., 0., 0.45);
        tree(
            k,
            mix([x, y, 0.45], c, 0.55 * i as f64),
            0.73 + 0.16 * noise(i),
            i + 3 * x as i32,
        )
    }
}
fn pedestrian(k: &mut Kit, x: f64, y: f64, j: i32) {
    let a = TAU * noise(j);
    let h = 0.902 + 0.171 * noise(j * 7);
    let at = |u: f64, v: f64, z: f64| {
        [
            x + u * a.cos() - v * a.sin(),
            y + u * a.sin() + v * a.cos(),
            h * z,
        ]
    };
    let shirt = ["Copper", "Ivory", "RailGlass", "Pewter", "Gasket"][j as usize % 5];
    k.oval("Head", "Pewter", at(0., 0., 1.594), [0.105, 0.1, 0.139]);
    k.turned(
        "Coat",
        shirt,
        at(0., 0., 0.),
        &[[0.765, 0.157], [1., 0.133], [1.33, 0.186], [1.436, 0.104]],
        10,
    );
    for d in [-1., 1.] {
        bar(
            k,
            "Gasket",
            at(0.154 * d, 0.107 * d, 0.024),
            at(0., 0.076 * d, 0.843),
            0.127,
        );
        bar(
            k,
            shirt,
            at(-0.14 * d, 0.22 * d, 0.85),
            at(0., 0.17 * d, 1.347),
            0.085,
        );
    }
}
fn site(k: &mut Kit) {
    k.block("Street", "Asphalt", [0., 0., -0.56], [920., 800., 0.33]);
    k.block(
        "Courtyard",
        "Granite",
        [0., 0., -0.231],
        [319., 201., 0.231],
    );
    // Inlaid stone bands and paving joints follow the sweep of the entrance.
    for i in -36..=36 {
        let curve = |offset: f64| {
            grad(72)
                .map(|u| {
                    let x = (u - 0.5) * 318.;
                    [
                        x,
                        2.54 * i as f64 + 6.4 * (x * 0.049 + i as f64 * 0.026).cos() + offset,
                        0.012,
                    ]
                })
                .collect()
        };
        panel(
            k,
            "Paving",
            "Paver",
            vec![curve(0.), curve(if i % 5 == 0 { 0.745 } else { 0.042 })],
        );
    }
    for i in -61..=61 {
        k.block(
            "Joint",
            "Paver",
            [i as f64 * 2.55, 0., 0.],
            [0.032, 198., 0.008],
        )
    }
    for (x, y, r, a) in [
        (-99., -40., 13., 0.56),
        (-60., -42., 8., 1.04),
        (-81., -4., 7., 0.04),
        (-115., -72., 26., 0.37),
        (16., -74., 15., 0.69),
        (120., -55., 21., 0.94),
        (17., -13., 13., -0.73),
        (-18., 59., 16., 1.23),
        (-128., 55., 18., 1.04),
    ] {
        island(k, x, y, r, a)
    }
    for (i, (x, y)) in [
        (-78., -46.),
        (-76.8, -46.8),
        (-89., -27.),
        (-90., -27.),
        (-66., -29.),
        (-69., -29.),
        (-58., -20.),
        (-48., -20.),
        (-56., -15.),
        (-50., -21.),
        (-72., -7.),
        (-70., -6.),
        (-105., -28.),
    ]
    .into_iter()
    .enumerate()
    {
        pedestrian(k, x, y, i as i32)
    }
    for s in [-1., 1.] {
        for i in -12_i32..=12 {
            let x = i as f64 * 12.;
            tree(k, [x, 94. * s, 0.], 0.76 + 0.46 * noise(i), i);
            if i.abs() < 8 {
                tree(k, [s * 151., x, 0.], 1. + 0.25 * noise(i), i + 13)
            }
        }
        for i in -33..=33 {
            let v = i as f64 * 8.;
            for d in [-4., 4.] {
                if v.abs() < 153. || v.abs() > 183. {
                    k.block(
                        "Lane",
                        "Granite",
                        [v, 112. * s + d, -0.23],
                        [3.7, 0.17, 0.01],
                    )
                }
                if v.abs() < 95. || v.abs() > 125. {
                    k.block(
                        "Lane",
                        "Granite",
                        [171. * s + d, v, -0.23],
                        [0.17, 3.7, 0.01],
                    )
                }
            }
        }
        for d in [-1., 1.] {
            for i in -7..=7 {
                let v = i as f64 * 1.27;
                k.block(
                    "Crosswalk",
                    "Concrete",
                    [s * 151., 112. * d + v, -0.229],
                    [5.1, 0.59, 0.011],
                );
                k.block(
                    "Crosswalk",
                    "Concrete",
                    [s * 171. + v, 92. * d, -0.229],
                    [0.59, 5.1, 0.011],
                );
            }
        }
        // Low, neutral massing around the site gives a scale without a false skyline.
        k.block(
            "Sidewalk",
            "Paver",
            [0., s * 258., -0.23],
            [365., 269., 0.215],
        );
        k.block(
            "Sidewalk",
            "Paver",
            [321. * s, 0., -0.23],
            [276., 786., 0.215],
        );

        for row in 0..=3 {
            for i in -6_i32..=6 {
                let v = i as f64 * 52.;
                let key = i + 83 * row + 15 * s as i32;
                for (x, y, on_avenue) in [
                    (v, s * (157. + row as f64 * 62.), true),
                    (s * (220. + row as f64 * 65.), v, false),
                ] {
                    if on_avenue && x.abs() > 166. {
                        continue;
                    }
                    let floors = if y < 0. && x.abs() < 184. || x > 0. && y < 110. {
                        3
                    } else {
                        4 + (noise(key) * 8.) as i32
                    };
                    let w = 26. + noise(5 * key) * 19.;
                    let d = 29. + noise(3 * key) * 16.;
                    let h = 3.81 * floors as f64;
                    k.block("Block", "Spandrel", [x, y, -0.025], [w, d, h]);
                    for j in 1..=floors {
                        k.block(
                            "Spandrel",
                            "Concrete",
                            [x, y, j as f64 * 3.81 - 1.79],
                            [w + 0.33, d + 0.33, 1.83],
                        );
                    }
                    for a in [-1., 1.] {
                        for b in -3..=3 {
                            k.block(
                                "Pier",
                                "Concrete",
                                [x + w * b as f64 * 0.152, y + a * d * 0.5, -0.012],
                                [1.02, 0.49, h],
                            );
                            k.block(
                                "Pier",
                                "Concrete",
                                [x + a * w * 0.5, y + d * b as f64 * 0.152, -0.012],
                                [0.49, 1.02, h],
                            );
                        }
                    }
                    k.block("Roof", "Paver", [x, y, h + 0.027], [w - 2., d - 2., 0.18]);
                    k.block(
                        "Service",
                        "Concrete",
                        [x + w * 0.11, y - d * 0.16, h + 0.17],
                        [w * 0.47, d * 0.244, 2.24],
                    );
                    for j in 0..3 {
                        k.block(
                            "Vent",
                            "Spandrel",
                            [x - w * 0.24 + j as f64 * 5., y + d * 0.203, h + 0.17],
                            [3.46, 4.3, 0.71],
                        );
                    }
                    if row == 0 {
                        for j in -2..=2 {
                            let pos = if on_avenue {
                                [x + j as f64 * 9., s * 128., 0.]
                            } else {
                                [s * 188., y + j as f64 * 9., 0.]
                            };
                            tree(k, pos, 1.31 + noise(key + j) * 0.67, key + j);
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn scene() -> Value {
    let mut k = Kit::new();
    for (m, c, metal, roughness) in [
        ("Shell", [0.855, 0.87, 0.898], 0.188, 0.328),
        ("Curtain", [0.052, 0.106, 0.147], 0.582, 0.139),
        ("Lobby", [0.046, 0.081, 0.094], 0.504, 0.169),
        ("Zinc", [0.386, 0.434, 0.469], 0.52, 0.315),
        ("Pewter", [0.219, 0.247, 0.266], 0.621, 0.277),
        ("Gasket", [0.012, 0.022, 0.026], 0.192, 0.374),
        ("Granite", [0.448, 0.446, 0.423], 0.03, 0.659),
        ("Paver", [0.314, 0.317, 0.312], 0.07, 0.694),
        ("Hedge", [0.082, 0.188, 0.051], 0.017, 0.611),
        ("Bark", [0.132, 0.081, 0.044], 0., 0.92),
        ("Lawn", [0.243, 0.374, 0.096], 0.019, 0.661),
        ("Copper", [0.716, 0.335, 0.146], 0.615, 0.284),
        ("RoofGlass", [0.087, 0.15, 0.17], 0.411, 0.252),
        ("RailGlass", [0.225, 0.43, 0.49], 0.23, 0.167),
        ("Spandrel", [0.109, 0.132, 0.145], 0.19, 0.385),
        ("Concrete", [0.338, 0.36, 0.39], 0.06, 0.591),
        ("Asphalt", [0.078, 0.087, 0.091], 0.014, 0.741),
    ] {
        k.mat(m, c, metal, roughness)
    }
    for wing in WINGS {
        for i in 0..wing.levels {
            shell_floor(&mut k, wing, i)
        }
        crown(&mut k, wing)
    }
    connect(&mut k);
    site(&mut k);
    let mut project = k.project(
        [0.422, 0.454, 0.487],
        0.603,
        vec![
            shot([194., -316., 272.], [9., -5., 22.], 47.),
            shot(PLAZA_EYE, [-61., 17., 27.], 21.),
            shot([0., -1., 475.], [0., 0., 21.], 44.),
            shot([186., -47., 145.], [40., -8., 46.], 34.),
            shot([-85., -57., 1.76], [-97., -39., 3.65], 48.),
        ],
    );
    project["art"]["materials"] = json!({"Curtain":{"coat_f0":0.106,"coat_roughness":0.061,"panel_warp":0.002},"Lobby":{"coat_f0":0.123,"coat_roughness":0.081}});
    let art = &mut project["art"];
    art.as_object_mut().unwrap().remove("softboxes");
    art["direct"] = json!(5.24);
    art["sky_radiance"] = json!(1.08);
    art["fill"] = json!(0.83);
    art["warmth"] = json!(0.84);
    art["haze"] = json!(0.00018);
    art["sun_angle"] = json!(1.65);
    project["views"][1]["spp"] = json!(512);
    project
}
