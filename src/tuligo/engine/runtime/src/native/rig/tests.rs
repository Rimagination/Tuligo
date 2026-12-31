use super::*;
#[test]
fn fitted_suit_and_bare_feet_keep_contact() {
    for (outfit, h) in [("suit", 1.63), ("sport", 1.95)] {
        let mut job = geometry::human::example().unwrap();
        job["model"]["human"] = json!({"outfit":outfit,"height_m":h,"heads":7.5,"build":1.1});
        let bytes = geometry::model(&job["model"]).unwrap();
        let (mesh, take) = prepare(&job, bytes, 10).unwrap();
        let take = take.unwrap();
        assert_eq!(take.report["bones"].as_array().unwrap().len(), 47);
        assert_eq!(
            take.report["sole_check"]["passed"], true,
            "{}",
            take.report["sole_check"]
        );
        assert_eq!(take.report["gait"]["frames"], 96);
        assert!(geometry::inspect(&mesh, None).is_ok());
    }
}
#[test]
fn left_index_flex_moves_only_left_hand() {
    let mut job = geometry::human::example().unwrap();
    job["model"]["human"] = json!({"outfit":"sport"});
    job["video"] = json!({"fps":24,"keyframes":[{"frame":0,
        "joints":{"finger2-1.L":{"rotation_deg":[0,0,0]},"finger2-2.L":{"rotation_deg":[0,0,0]}}},{"frame":10,
        "joints":{"finger2-1.L":{"rotation_deg":[37,0,0]},"finger2-2.L":{"rotation_deg":[32,0,0]}}}]});
    let data = geometry::model(&job["model"]).unwrap();
    let open = prepare(&job, data.clone(), 0).unwrap().0;
    let closed = prepare(&job, data, 10).unwrap().0;
    let buf = |bytes: &[u8]| {
        let asset = geometry::Buffer::parse(bytes).unwrap();
        asset.doc["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let acc = asset
                    .accessor(&m["primitives"][0]["attributes"]["POSITION"], 3)
                    .unwrap();
                (
                    m["name"].as_str().unwrap().to_owned(),
                    (0..acc.count)
                        .map(|i| Vec3::from(acc.values::<3>(i)))
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    let after = buf(&closed);
    let mut changed = 0;
    for (name, src) in buf(&open) {
        for (a, b) in src.iter().zip(&after[&name]) {
            if a.distance(*b) > 1e-5 {
                assert_eq!(name, "Hand.L");
                changed += 1;
            }
        }
    }
    assert!(changed > 40 && changed < 800, "{changed}");
}

fn project() -> Value {
    json!({"model":{"metres_per_unit":1,"parts":[{"kind":"box","name":"Bar","origin":[1,0,0],"params":{"size":[0.2,0.2,1.0]},"material":"Marble"}]},
        "rig":{"bones":{"base":{"pivot_m":[0,0,0]},"hinge":{"parent":"base","pivot_m":[1,0,0]}},"bindings":{"Bar":"hinge"}},
        "video":{"fps":24,"keyframes":[{"frame":0,"joints":{"hinge":{"rotation_deg":[0,0,0]}}},{"frame":8,"joints":{"hinge":{"rotation_deg":[0,90,0]}}}]}})
}
#[test]
fn local_pivot_export_and_reimport_preserve_world_coordinates() {
    let v = project();
    let data = geometry::model(&v["model"]).unwrap();
    let (b, take) = prepare(&v, data, 8).unwrap();
    let exported = take.unwrap().rigged;
    let (doc, _) = geometry::animated_document(&exported).unwrap();
    assert_eq!(doc["skins"][0]["joints"].as_array().unwrap().len(), 2);
    assert!(doc["meshes"][0]["primitives"][0]["attributes"]["JOINTS_0"].is_u64());
    let (again, _) = prepare(
        &json!({"video":{"fps":48,"animation":{},"keyframes":[{"frame":0},{"frame":16}]}}),
        exported,
        16,
    )
    .unwrap();
    assert_eq!(b, again);
    let report = geometry::inspect(&again, None).unwrap();
    let center = &report["bounds"]["center_m"];
    assert!((center[0].as_f64().unwrap() - 1.5).abs() < 1e-5);
    assert!(center[2].as_f64().unwrap().abs() < 1e-5);
}
#[test]
fn rejects_cycles_unknown_nodes_and_unusable_weights() {
    let mut p = project();
    let data = geometry::model(&p["model"]).unwrap();
    p["rig"]["bones"]["base"]["parent"] = "hinge".into();
    assert!(prepare(&p, data.clone(), 0).is_err());
    p["rig"]["bones"]["base"] = json!({"pivot_m":[0,0,0]});
    for b in [
        json!({"Bar":"missing"}),
        json!({"Wrong":"hinge"}),
        json!({"Bar":{"weights":[{"hinge":1}]}}),
        json!({"Bar":{"chain":["base","base"]}}),
    ] {
        p["rig"]["bindings"] = b;
        assert!(prepare(&p, data.clone(), 0).is_err());
    }
    p["rig"]["bindings"] = json!({"Bar":{"auto":true}});
    let (_, t) = prepare(&p, data, 2).unwrap();
    assert!(t.unwrap().report["vertices"].as_u64().unwrap() > 0);
}
#[test]
fn full_body_checks_deformed_sole_vertices_and_rejects_incorrect_shoes() {
    let mut job = parse(include_bytes!("../walk.json")).unwrap();
    let mesh = geometry::model(&job["model"]).unwrap();
    let (_, t) = prepare(&job, mesh.clone(), 0).unwrap();
    let take = t.unwrap();
    assert_eq!(take.report["sole_check"]["passed"], true);
    assert!(
        take.report["sole_check"]["L"]["vertex_pairs"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(take.report["blended_vertices"].as_u64().unwrap() > 100);
    job["rig"]["bindings"]["Heel.L"] = json!("head");
    job["rig"]["bindings"]["Outsole.L"] = json!("head");
    let (_, t) = prepare(&job, mesh, 0).unwrap();
    assert_eq!(t.unwrap().report["review_required"], true);
}
#[test]
fn standard_glb_playback_can_retime_and_sample_an_intermediate_pose() {
    let mut v = project();
    v["video"]["keyframes"][1]["frame"] = json!(1);
    let mesh = geometry::model(&v["model"]).unwrap();
    let (_, t) = prepare(&v, mesh, 0).unwrap();
    let (b,_)=prepare(&json!({"video":{"fps":48,"animation":{"speed":1.0},"keyframes":[{"frame":0},{"frame":2}]}}),t.unwrap().rigged,1).unwrap();
    let r = geometry::inspect(&b, None).unwrap();
    let c = &r["bounds"]["center_m"];
    let half = 0.5f64.sqrt() * 0.5;
    assert!((c[0].as_f64().unwrap() - 1. - half).abs() < 1e-5);
    assert!((c[2].as_f64().unwrap() - half).abs() < 1e-5);
}
