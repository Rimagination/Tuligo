//! Z-up, metre-scale broadleaf trees. Based on park_trees.py's scaffold and folded sprays.
use super::{shapes::Mesh, *};
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::f64::consts::TAU;

const TURN: f64 = 2.399963229728653;
pub(super) struct Foliage {
    pub name: String,
    pub material: Value,
    pub mesh: Mesh,
}

fn radial(a: f64) -> V {
    V::new(a.cos(), a.sin(), 0.)
}

fn wood(m: &mut Mesh, a: V, b: V, r: f64, tip: f64, sides: usize) -> Result<()> {
    let axis = (b - a).normalize();
    let x = axis.any_orthonormal_vector();
    let y = axis.cross(x);
    m.grid(2, sides, true, true, |row, i| {
        let (sin, cos) = (TAU * i as f64 / sides as f64).sin_cos();
        let (p, w) = if row == 0 { (a, r) } else { (b, tip) };
        p + w * (cos * x + sin * y)
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Near,
    Mid,
    Far,
}

fn spray(m: &mut Mesh, root: V, axis: V, span: V, detail: Detail) {
    // A folded, two-sided spray lets light through the gaps between twigs.
    let i = m.points.len() as u32;
    let mid = root + axis * 0.47;
    let fold = axis.cross(span).normalize() * axis.length() * 0.093;
    m.points.extend([root, mid - span, root + axis, mid + span]);
    if detail == Detail::Far {
        m.indices.extend([i, i + 1, i + 3, i + 3, i + 1, i + 2]);
    } else {
        m.points.push(mid + fold);
        for j in 0..4 {
            m.indices.extend([i + j, i + (j + 1) % 4, i + 4]);
        }
        if detail == Detail::Near {
            m.points.push(mid - fold * 0.42);
            for j in 0..4 {
                m.indices.extend([i + (j + 1) % 4, i + j, i + 5]);
            }
        }
    }
}

pub(super) fn build(p: &Value) -> Result<(Mesh, Vec<Foliage>)> {
    fields(
        p,
        &[
            "height",
            "crown_width",
            "species",
            "season",
            "seed",
            "detail",
        ],
    )?;
    let h = positive(p, "height")?;
    let width = positive(p, "crown_width")?;
    if !(0.5..=100.).contains(&h) || !(0.25..=80.).contains(&width) {
        return Err("tree height must be 0.5..100 m and crown_width 0.25..80 m".into());
    }
    if width > 2. * h {
        return Err("tree crown_width exceeds twice its height".into());
    }
    let radius = width * 0.5;
    let opt = |key, default| p.get(key).map_or(Ok(default), |_| string(p, key));
    let species = opt("species", "plane")?;
    let season = opt("season", "summer")?;
    let seed = p
        .get("seed")
        .map_or(Ok(0), |v| v.as_u64().ok_or("invalid tree seed"))?;
    let detail = match opt("detail", "mid")? {
        "near" => Detail::Near,
        "mid" => Detail::Mid,
        "far" => Detail::Far,
        _ => return Err("expected tree detail near, mid or far".into()),
    };
    // Crown base, taper and upper branch angle vary by habit.
    let (base, taper, lift, summer, autumn) = match species {
        "plane" => (
            0.34,
            4.2,
            0.117,
            [0.158, 0.286, 0.049],
            [0.613, 0.267, 0.046],
        ),
        "ginkgo" => (
            0.30,
            1.42,
            0.17,
            [0.225, 0.356, 0.041],
            [0.907, 0.559, 0.029],
        ),
        "maple" => (
            0.24,
            2.75,
            0.101,
            [0.083, 0.215, 0.045],
            [0.675, 0.071, 0.022],
        ),
        _ => return Err("expected tree species plane, ginkgo or maple".into()),
    };
    let color: [f64; 3] = match season {
        "spring" => [0.342, 0.498, 0.083],
        "summer" => summer,
        "autumn" => autumn,
        "winter" => [0.; 3],
        _ => return Err("expected tree season spring, summer, autumn or winter".into()),
    };
    let (sides, shoots, sprays, scale) = match detail {
        Detail::Near => (9, 8, 39, 0.139),
        Detail::Mid => (6, 6, 11, 0.29),
        Detail::Far => (4, 3, 8, 0.465),
    };
    let mut bark = Mesh::default();
    let mut leaves: [Mesh; 3] = std::array::from_fn(|_| Mesh::default());
    // Keep major limbs stable when leaf density or season changes.
    let mut layout = StdRng::seed_from_u64(seed);
    let mut twigs = StdRng::seed_from_u64(seed ^ 0xba245);
    let mut leaf = StdRng::seed_from_u64(seed ^ 0x4d891);
    let lean = radial(layout.gen_range(0.0..TAU)) * radius * layout.gen_range(0.045..0.169);
    let trunk = (0.055 * radius).min(0.029 * h);
    let leader = |t: f64| V::Z * h * t + lean * (t - base * 0.52).max(0.).powi(2);
    let levels = [0., base * 0.52, base, base + 0.16, base + 0.31, 0.79, 0.93];
    let widths = [1.29, 1.0, 0.88, 0.68, 0.49, 0.31, 0.085];
    for j in 0..levels.len() - 1 {
        wood(
            &mut bark,
            leader(levels[j]),
            leader(levels[j + 1]),
            widths[j] * trunk,
            widths[j + 1] * trunk,
            sides + 2,
        )?;
    }
    let count = layout.gen_range(13..=16);
    let phase = layout.gen_range(0.0..TAU);
    for i in 0..count {
        let t = i as f64 / (count - 1) as f64;
        let angle = phase + i as f64 * TURN + layout.gen_range(-0.24..0.24);
        let spread = radius * (0.8 - 0.66 * t.powf(taper)) * layout.gen_range(0.82..1.07);
        let start = leader(base + (0.81 - base) * t);
        let end = leader(base + (0.91 - base) * t + (1. - t) * lift) + radial(angle) * spread;
        let elbow = start.lerp(end, 0.48)
            + radial(angle + 1.57) * radius * layout.gen_range(-0.08..0.08)
            - V::Z * h * 0.028;
        wood(&mut bark, start, elbow, trunk * 0.54, trunk * 0.31, sides)?;
        wood(&mut bark, elbow, end, trunk * 0.32, trunk * 0.084, sides)?;
        for j in 0..shoots {
            let root = end.lerp(elbow, twigs.gen_range(0.0..0.55));
            let az = angle + j as f64 * TAU / shoots as f64 + twigs.gen_range(-0.35..0.35);
            let tip = root
                + radius * radial(az) * twigs.gen_range(0.139..0.31)
                + V::Z * h * twigs.gen_range(-0.05..0.123);
            if detail != Detail::Far || season == "winter" {
                wood(&mut bark, root, tip, trunk * 0.16, trunk * 0.037, 4)?;
            }
            if season == "winter" {
                continue;
            }
            for k in 0..sprays {
                let u = (k as f64 + leaf.gen_range(0.05..0.95)) / sprays as f64;
                let a = az + k as f64 * TURN + leaf.gen_range(-0.42..0.42);
                let pitch = leaf.gen_range(-0.61..0.77) + 0.25 * u;
                let dir = radial(a) * pitch.cos() + V::Z * pitch.sin();
                let across = V::Z.cross(radial(a));
                let roll = (across + dir.cross(across) * leaf.gen_range(-0.72..0.72)).normalize();
                let len = scale * radius * leaf.gen_range(0.71..1.31);
                let shade = 0.45 * u + pitch * 0.13 + leaf.gen_range(0.0..0.76);
                let level = if shade < 0.42 {
                    0
                } else if shade < 0.87 {
                    1
                } else {
                    2
                };
                let pos = if detail == Detail::Far {
                    root
                } else {
                    root.lerp(tip, u)
                };
                spray(
                    &mut leaves[level],
                    pos,
                    dir * len,
                    roll * len * leaf.gen_range(0.237..0.418),
                    detail,
                );
            }
        }
    }
    // Normalize the entire tree together. The planting point remains fixed.
    let mut bounds = Bounds::new();
    for m in std::iter::once(&bark).chain(&leaves) {
        for &v in &m.points {
            bounds.extend(v);
        }
    }
    let size = bounds.hi - bounds.lo;
    let factor = V::new(width / size.x, width / size.y, h / size.z);
    for m in std::iter::once(&mut bark).chain(&mut leaves) {
        for v in &mut m.points {
            *v = (*v - V::Z * bounds.lo.z) * factor;
        }
    }
    let groups = leaves
        .into_iter()
        .enumerate()
        .filter(|(_, m)| !m.indices.is_empty())
        .map(|(i, mesh)| {
            let rgb = color.map(|c| (c * [0.55, 0.94, 1.41][i]).min(1.0_f64));
            Foliage {
                name: format!("Leaf.{species}.{season}.{i}"),
                material: json!({"color":rgb,"roughness":0.895}),
                mesh,
            }
        })
        .collect();
    Ok((bark, groups))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe() -> Value {
        json!({"metres_per_unit":1,"parts":[
            {"name":"Grove","kind":"tree","origin":[3,4,0.45],"material":"Bronze",
              "array":{"count":2,"step":[8,0,0]},
              "params":{"species":"ginkgo","seed":576,"height":8.3,"crown_width":5.1,"detail":"mid","season":"autumn"}}
        ]})
    }

    #[test]
    fn seeded_trees_roundtrip_with_named_foliage_and_array_offsets() {
        let mut scene = recipe();
        let glb = model(&scene).unwrap();
        assert_eq!(glb, model(&scene).unwrap());
        let rules = json!({"metres_per_unit":1,"rules":[
            {"id":"size","source":"recipe","kind":"size","mesh":"Grove_001","xyz_m":[5.1,5.1,8.3],"tol_m":0.00001},
            {"id":"base","source":"recipe","kind":"level","mesh":"Grove_002","face":"bottom","z_m":0.45,"tol_m":0.00001},
            {"id":"gap","source":"recipe","kind":"gap","axis":"x","a":"Grove_001","b":"Grove_002","gap_m":2.9,"tol_m":0.00001}
        ]});
        let report = inspect(&glb, Some(&rules)).unwrap();
        assert_eq!(report["summary"]["counts"]["match"], 3, "{report}");
        let (vertices, paints) = proof_mesh(&glb).unwrap();
        assert_eq!(paints.len(), 4);
        assert_eq!(paints[1]["name"], "Leaf.ginkgo.autumn.0");
        assert_eq!(
            vertices.len(),
            report["triangles"].as_u64().unwrap() as usize * 36
        );
        assert!(vertices.iter().all(|v| v.is_finite()));
        scene["parts"][0]["params"]["seed"] = json!(577);
        assert!(glb != model(&scene).unwrap());
    }

    #[test]
    fn detail_budget_and_winter_branches() {
        let mut scene = recipe();
        for species in ["plane", "maple", "ginkgo"] {
            scene["parts"][0]["params"]["species"] = json!(species);
            let mut previous = u64::MAX;
            for detail in ["near", "mid", "far"] {
                scene["parts"][0]["params"]["detail"] = json!(detail);
                let glb = model(&scene).unwrap();
                let report = inspect(&glb, None).unwrap();
                let n = report["triangles"].as_u64().unwrap();
                assert!(n < previous);
                previous = n;
            }
        }
        scene["parts"][0]["params"]["season"] = json!("winter");
        let (_, paints) = proof_mesh(&model(&scene).unwrap()).unwrap();
        assert_eq!(paints.len(), 1);
    }

    #[test]
    fn invalid_tree_parameters_are_rejected() {
        for (field, bad) in [
            ("height", json!(0)),
            ("crown_width", json!(81)),
            ("species", json!("other")),
            ("seed", json!(-1)),
            ("detail", json!("tiny")),
            ("season", json!("rainy")),
            ("unknown", json!(0)),
        ] {
            let mut scene = recipe();
            scene["parts"][0]["params"][field] = bad;
            assert!(model(&scene).is_err(), "{field}");
        }
    }
}
