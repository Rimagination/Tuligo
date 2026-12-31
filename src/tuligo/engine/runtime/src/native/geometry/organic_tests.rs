use super::*;

fn body_and_eye() -> Value {
    json!({"metres_per_unit":1,"parts":[
        {"name":"body","kind":"oval","material":"Marble","params":{"steps":4,"segments":32,"radii":[0.6,0.55,0.8]}},
        {"name":"eye","kind":"oval","material":"Marble","attach":{"parent":"body","uv":[0,0.5]},
          "params":{"steps":4,"segments":32,"radii":[0.075,0.07,0.05]}}
    ]})
}

#[test]
fn rounded_bspline_uses_even_spine_and_shared_poles() {
    let mut part = json!({"kind":"organic","params":{"profile":"bspline","steps":12,
        "sections":[[0,0,0,0,0],[0,0,0.1,0.4,0.5],[0,0,0.5,0.6,0.7],[0,0,0.9,0.4,0.5],[0,0,1,0,0]]}});
    let low = build(&part, &HashMap::new()).unwrap();
    part["params"]["steps"] = json!(24);
    let high = build(&part, &HashMap::new()).unwrap();
    for i in 0..low.rows() {
        for j in 0..low.n {
            assert!(low.at(i, j).distance(high.at(i * 2, j)) < 1e-12);
        }
    }
    assert_eq!(low.at(0, 0), V::ZERO);
    assert_eq!(low.at(low.rows() - 1, 0), V::Z);
    assert!(high.at(1, 0).z < 0.3 * low.at(1, 0).z);
    assert!((high.at(48, 0).y + (0.5 + 4. * 0.7 + 0.5) / 6.).abs() < 1e-12);
    let mesh = low.mesh().unwrap();
    assert_eq!(mesh.points.len(), 2 + (low.rows() - 2) * low.n);
    assert_eq!(mesh.indices.len() / 3, 2 * (mesh.points.len() - 2));
    part["params"]["profile"] = json!("unsupported");
    assert!(build(&part, &HashMap::new()).is_err());
}

#[test]
fn attachments_follow_revisions_and_reject_misses() {
    let mut doc = body_and_eye();
    for depth in [0.55, 0.42] {
        doc["parts"][0]["params"]["radii"][1] = json!(depth);
        let glb = model(&doc).unwrap();
        let result = inspect(&glb, None).unwrap();
        let y = number(&result["nodes"][1]["bounds"]["center_m"][1]).unwrap();
        assert!((y + depth).abs() < 1e-6);
        assert_eq!(
            document(&glb).unwrap().0["extras"]["tuligo_contacts"],
            json!([["eye", "body"]])
        );
    }
    for delta in [0.18, -0.20] {
        doc["parts"][1]["attach"]["offset_m"] = json!(delta);
        assert!(model(&doc).unwrap_err().contains("Detached"));
    }
    doc["parts"][1]["attach"]["uv"][1] = json!(1.);
    assert!(model(&doc).unwrap_err().contains("poles"));
    doc["parts"].as_array_mut().unwrap().reverse();
    assert!(model(&doc).unwrap_err().contains("earlier"));
}

#[test]
fn patch_seam_mirror_and_bent_limb() {
    let mut doc = body_and_eye();
    doc["parts"][0]["params"]["ground_m"] = json!(0);
    doc["parts"][1]["attach"]["uv"] = json!([0.12, 0.5]);
    let body = build(&doc["parts"][0], &HashMap::new()).unwrap();
    assert_eq!(
        body.sample([0., 0.5]).unwrap().0,
        body.sample([1., 0.5]).unwrap().0
    );
    doc["parts"].as_array_mut().unwrap().extend([
        json!({"name":"other","kind":"mirror","material":"Marble","params":{"of":"eye"}}),
        json!({"name":"mark","kind":"patch","material":"Marble","params":{"span_uv":[0.34,0.30],"thickness_m":0.025},"attach":{"parent":"body","uv":[0,0.5]}}),
        json!({"name":"limb","kind":"organic","material":"Marble","origin":[1,0,0],"params":{"axis":"path",
            "sections":[[0,0,0,0,0],[0,0,0.3,0.15,0.12],[0.1,0.1,0.6,0.13,0.10],[0.25,0.4,0.8,0,0]]}})
    ]);
    doc["contacts"] = json!([["other", "body"]]);
    let glb = model(&doc).unwrap();
    let report = inspect(&glb, None).unwrap();
    let nodes = &report["nodes"];
    assert_eq!(nodes[0]["bounds"]["min_m"][2], 0.0);
    assert_eq!(
        number(&nodes[1]["bounds"]["max_m"][0]).unwrap(),
        -number(&nodes[2]["bounds"]["min_m"][0]).unwrap()
    );
    // A reflected mesh must have positive signed volume, like the source.
    let meshes = prepare(list(&doc["parts"], 1).unwrap()).unwrap();
    for mesh in meshes.values() {
        let volume: f64 = mesh
            .indices
            .chunks_exact(3)
            .map(|tri| {
                let [p, q, r] = [tri[0], tri[1], tri[2]].map(|k| mesh.points[k as usize]);
                p.dot(q.cross(r))
            })
            .sum();
        assert!(volume > 0.);
    }
    doc["contacts"] = json!([["eye", "limb"]]);
    assert!(model(&doc).unwrap_err().contains("Detached"));
}

#[test]
fn smooth_joins_preserve_positions_and_embed_paint() {
    let mut doc = body_and_eye();
    let (plain, _) = proof_mesh(&model(&doc).unwrap()).unwrap();
    doc["soft_joins"] = json!([{"parts":["eye","body"],"radius_m":0.16}]);
    doc["materials"] = json!({"Tint":{"color":[0.9,0.4,0.1],"gradient":{"from_m":[0,0,-0.4],"to_m":[0,0,0.4],"color":[0.1,0.04,0.01]}}});
    doc["parts"][0]["material"] = json!("Tint");
    let glb = model(&doc).unwrap();
    let (g, b) = document(&glb).unwrap();
    assert_eq!(list(&g["images"], 1).unwrap().len(), 3);
    for image in list(&g["images"], 1).unwrap() {
        let v = &g["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
        let off = v["byteOffset"].as_u64().unwrap() as usize;
        assert_eq!(&b[off..off + 8], b"\x89PNG\r\n\x1a\n");
    }
    let p = &g["meshes"][0]["primitives"][0];
    assert_eq!(p["extras"]["tuligo_smooth"], true);
    assert!(p["attributes"]["TANGENT"].is_number());
    let (painted, _) = proof_mesh(&glb).unwrap();
    let mut max_change = 0f32;
    let mut u = (1f32, 0f32);
    for (a, b) in plain.chunks_exact(12).zip(painted.chunks_exact(12)) {
        assert_eq!(a[..3], b[..3]);
        let n = glam::Vec3::from_slice(&b[3..6]);
        assert!(n.is_normalized());
        max_change = max_change.max((n - glam::Vec3::from_slice(&a[3..6])).length());
        if b[11] == 0. {
            u = (u.0.min(b[6]), u.1.max(b[6]));
            assert!((0.099..=0.901).contains(&b[8]));
        }
    }
    assert!(max_change > 0.05 && u.0 > 0. && u.1 < 1. && u.1 - u.0 > 0.99);
    doc["soft_joins"][0]["radius_m"] = json!(0);
    assert!(model(&doc).unwrap_err().contains("soft join"));
}

#[test]
fn fused_skin_has_one_shell_with_visible_regions() {
    let mut doc = body_and_eye();
    doc["parts"][1]["params"]["radii"] = json!([0.28, 0.29, 0.3]);
    doc["fusion"] = json!({"parts":["body","eye"],"cell_m":0.045,"radius_m":0.14,
        "joints":{"eye":{"radius_m":0.2,"center_m":[0,-0.55,0],"reach_m":0.6}},
        "tint":{"color":[0.05,0.02,0.01],"weights":{"eye":1}}});
    let glb = model(&doc).unwrap();
    let (g, _) = document(&glb).unwrap();
    let r = &g["extras"]["tuligo_fusion"];
    assert_eq!(r["closed"], 1);
    assert_eq!(r["nonmanifold_vertices"], 0);
    assert_eq!(
        number(&r["vertices"]).unwrap() - number(&r["edges"]).unwrap()
            + number(&r["triangles"]).unwrap(),
        2.
    );
    assert!(number(&r["shared_edges"][0][2]).unwrap() > 8.);
    assert!(g["meshes"][0]["primitives"][0]["attributes"]["_TULIGO_PART"].is_number());
    assert_eq!(inspect(&glb, None).unwrap()["summary"]["scene_objects"], 1);
    assert!(proof_mesh(&glb).unwrap().0.iter().all(|x| x.is_finite()));
    doc["parts"][1].as_object_mut().unwrap().remove("attach");
    doc["parts"][1]["origin"] = json!([0, -1.45, 0]);
    assert!(model(&doc).unwrap_err().contains("one closed"));
}

// The sharp prism and the curved cap exercise both a crease and a seam.
#[test]
fn sparse_modes_preserve_closed_topology_and_determinism() {
    let mut doc = json!({"metres_per_unit":1,"parts":[
        {"name":"base","kind":"organic","material":"Marble","params":{"sections":[[0,0,-0.42,0.66,0.66],[0,0,0.42,0.66,0.66]],"steps":6,"segments":8}},
        {"name":"button","kind":"oval","origin":[0,0,0.42],"material":"Marble","params":{"radii":[0.34,0.34,0.34]}}],
        "fusion":{"parts":["base","button"],"cell_m":0.045,"radius_m":0,"backend":"dense"}});
    let old = model(&doc).unwrap();
    let (dense, _) = document(&old).unwrap();
    let reference = &dense["extras"]["tuligo_fusion"];
    doc["fusion"]["backend"] = json!("sparse");
    for mode in ["smooth", "feature", "adaptive"] {
        doc["fusion"]["surface"] = json!(mode);
        let glb = model(&doc).unwrap();
        assert_eq!(glb, model(&doc).unwrap());
        let (g, _) = document(&glb).unwrap();
        let r = &g["extras"]["tuligo_fusion"];
        let s = &r["sampling"];
        assert_eq!(s["backend"], "sparse");
        assert!(number(&s["band_samples"]).unwrap() < number(&s["grid_points"]).unwrap() * 0.5);
        assert_eq!(r["closed"], 1);
        assert_eq!(r["nonmanifold_vertices"], 0);
        assert_eq!(
            number(&r["triangles"]).unwrap(),
            number(&reference["triangles"]).unwrap() + 2. * number(&s["refined_edges"]).unwrap()
        );
        assert_eq!(
            number(&s["refined_edges"]).unwrap() > 0.,
            mode == "adaptive"
        );
        if mode == "smooth" {
            let x = proof_mesh(&old).unwrap().0;
            let y = proof_mesh(&glb).unwrap().0;
            assert_eq!(x.len(), y.len());
            for (a, b) in x.chunks_exact(12).zip(y.chunks_exact(12)) {
                assert!((0..3).all(|i| (a[i] - b[i]).abs() < 2e-5));
            }
        }
    }
    doc["fusion"]["backend"] = json!("gpu");
    assert!(model(&doc).is_err());
    doc["fusion"]["backend"] = json!("auto");
    doc["fusion"]["surface"] = json!("unknown");
    assert!(model(&doc).is_err());
}
