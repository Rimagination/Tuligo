use super::*;
fn uneven(transfer: bool) -> Gait {
    Gait::parse(
        &json!({"weight_transfer":transfer,"strikes":[[-27,-1.2],[-14,-0.59],[0,0],
        [13,0.625],[27,1.238],[39,1.83],[52,2.43]]}),
        24,
        38,
    )
    .unwrap()
}

#[test]
fn uneven_strikes_have_contact_and_no_pops() {
    for transfer in [false, true] {
        let g = uneven(transfer);
        let rest = skeleton::rest(&g);
        let mut metrics = Metrics::default();
        for i in 0..270 {
            let t = i as f64 * 0.1;
            let (pose, feet, _) = skeleton::frame(&g, &rest, t).unwrap();
            metrics.check(&g, &pose, &feet).unwrap();
            for f in &feet {
                let pos = f.description();
                let bottom = pos["heel_m"][2]
                    .as_f64()
                    .unwrap()
                    .min(pos["toe_m"][2].as_f64().unwrap());
                assert!(bottom >= -1e-9 && (!f.planted || bottom.abs() < 1e-9));
            }
            if (3.0..=9.).contains(&t) {
                let pos = feet[0].description();
                let p = V::from_array(vector(&pos["shoe_origin_m"], "point").unwrap());
                assert!(p.distance(V::new(0., -0.09, 0.)) < 1e-9);
            }
        }
        assert!(metrics.dual > 0 && metrics.slip < 1e-10);
        for t in [0., 13., 27.] {
            let (a, _, _) = skeleton::frame(&g, &rest, t - 1e-6).unwrap();
            let (b, _, _) = skeleton::frame(&g, &rest, t + 1e-6).unwrap();
            for (k, bone) in a {
                assert!(bone.abs_diff_eq(b[&k], 1e-6), "{k} at {t}");
            }
        }
    }
}

#[test]
fn pelvis_accepts_load_and_limbs_remain_connected() {
    let g = uneven(true);
    let rest = skeleton::rest(&g);
    let at = |t| skeleton::frame(&g, &rest, t).unwrap().0;
    assert!(at(7.)["pelvis"].w_axis.z - at(1.)["pelvis"].w_axis.z > 0.026);
    let a = at(0.);
    assert!(a["hand.L"].w_axis.x < a["hand.R"].w_axis.x);
    let b = at(13.);
    assert!(b["hand.L"].w_axis.x > b["hand.R"].w_axis.x);
    for t in [0., 6., 13., 20., 27.] {
        let pose = at(t);
        for (parent, child) in [
            ("pelvis", "spine"),
            ("pelvis", "thigh.L"),
            ("thigh.R", "shin.R"),
            ("shin.L", "foot.L"),
            ("chest", "upper_arm.L"),
            ("upper_arm.R", "forearm.R"),
            ("forearm.L", "hand.L"),
            ("neck", "head"),
        ] {
            let bind = pose[parent] * rest[parent].inverse();
            assert!((bind * rest[child].w_axis).abs_diff_eq(pose[child].w_axis, 1e-9));
        }
    }
}

#[test]
fn automatic_pace_and_bind_pose() {
    let w = solve(&json!({}), 24, 72).unwrap();
    assert_eq!(w.poses.len(), 72);
    assert_eq!(w.rest.len(), 17);
    assert!(w.rest["foot.L"]
        .w_axis
        .truncate()
        .abs_diff_eq(V::new(-0.007, -0.09, 0.109), 1e-10));
    assert_eq!(w.report["contact_checked"], true);
    assert!((w.report["speed_mps"].as_f64().unwrap() - 1.2).abs() < 1e-10);
    let custom = solve(
        &json!({"speed_mps":1.1,"cadence_spm":120,"origin_m":[2.,3.,4.]}),
        30,
        60,
    )
    .unwrap();
    assert!((custom.report["step_m"].as_f64().unwrap() - 0.55).abs() < 1e-10);
    assert!(custom.poses[0]["pelvis"].w_axis.z > 4.9);
    assert_eq!(custom.rest, w.rest);
}

#[test]
fn curved_shoe_uses_the_lower_envelope() {
    let profile = [
        [-0.08, 0.012],
        [-0.065, 0.],
        [0., 0.015],
        [0.135, 0.],
        [0.17, 0.003],
        [0.21, 0.02],
    ];
    let g = Gait::parse(&json!({"sole_profile":profile}), 24, 50).unwrap();
    let rest = skeleton::rest(&g);
    let mut metrics = Metrics::default();
    for i in 0..400 {
        let (pose, feet, _) = skeleton::frame(&g, &rest, i as f64 * 0.1).unwrap();
        metrics.check(&g, &pose, &feet).unwrap();
        for (n, s) in SIDES.iter().enumerate() {
            let key = format!("foot.{s}");
            let skin = pose[&key] * rest[&key].inverse();
            let y = rest[&key].w_axis.y;
            let lowest = profile
                .iter()
                .map(|&[x, z]| skin.transform_point3(V::new(x, y, z)).z)
                .fold(f64::INFINITY, f64::min);
            assert!(lowest >= -1e-9 && (!feet[n].planted || lowest.abs() < 1e-9));
        }
    }
    assert!(metrics.slip < 1e-9);
}

#[test]
fn output_roundtrips_world_transforms_and_contacts() {
    let mut feet = vec![];
    let walk = compute(&json!({"step_m":0.52}), 30, 24, |pair| feet.push(pair)).unwrap();
    let mut buf = vec![];
    write_animation(&mut buf, &walk, &feet).unwrap();
    let doc: Value = serde_json::from_slice(&buf).unwrap();
    assert_eq!(doc["rest"]["pelvis"][14], walk.rest["pelvis"].w_axis.z);
    assert_eq!(doc["contacts"][0]["L"]["planted"], true);
    assert_eq!(
        doc["poses"][23]["foot.R"],
        json!(walk.poses[23]["foot.R"].to_cols_array())
    );
    assert_eq!(doc["report"], walk.report);
}

#[test]
fn invalid_pace_events_and_unreachable_ik() {
    assert!(skeleton::knee(V::ZERO, V::Z * 1.8, 0.441, 0.458, V::X).is_err());
    assert!(skeleton::knee(V::ZERO, V::Z * 0.8, 0.441, 0.458, V::Z).is_err());
    assert!(contacts::sample(&uneven(true), 53.).is_err());
    for v in [
        json!({"speed_mps":-1}),
        json!({"stance":0.52}),
        json!({"speed_mps":1.,"step_m":0.8,"cadence_spm":120}),
        json!({"strikes":[[-1,-1],[0,0],[2,1],[3,2]]}),
        json!({"strikes":[[-1,-1],[0,0],[35,-1],[40,2]]}),
        json!({"sole_profile":[[0.,0.],[1.,2.]]}),
        json!({"weight_transfer":1}),
        json!({"bad":0}),
    ] {
        assert!(solve(&v, 24, 24).is_err(), "{v}");
    }
}
