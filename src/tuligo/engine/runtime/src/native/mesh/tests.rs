use super::*;

fn damaged() -> Mesh {
    Mesh {
        points: vec![V::ZERO, V::X, V::Y, V::Z, V::NEG_X, V::NEG_Y, V::NEG_Z],
        faces: vec![
            [0, 2, 1],
            [0, 3, 1],
            [0, 3, 2],
            [0, 3, 2],
            [1, 1, 2],
            [4, 5, 6],
        ],
        ..Mesh::default()
    }
}
#[test]
fn clean_orient_fill_and_remove_small_island() {
    let mut m = damaged();
    let mut stats = Stats::default();
    let mut c = repair::Changes::default();
    m.repair(&mut stats, &mut c, 3, 1).unwrap();
    let s = measure(&[m]).unwrap();
    assert_eq!(s["triangles"], 4);
    assert_eq!(s["boundary_edges"], 0);
    assert_eq!(s["components"], 1);
    for key in [
        "duplicates",
        "degenerate",
        "removed_triangles",
        "filled_holes",
    ] {
        assert_eq!(c.json()[key], 1);
    }
    assert!(stats.nonmanifold > 0);
}
#[test]
fn outer_loop_of_flat_sheet_is_not_a_hole() {
    let mut m = Mesh {
        points: vec![V::ZERO, V::X, V::X + V::Y, V::Y],
        faces: vec![[1, 2, 3], [1, 3, 0]],
        ..Mesh::default()
    };
    m.repair(&mut Stats::default(), &mut repair::Changes::default(), 4, 0)
        .unwrap();
    assert_eq!(m.faces.len(), 2);
}
#[test]
fn no_default_caps_or_fragment_deletion() {
    let mut m = damaged();
    m.repair(&mut Stats::default(), &mut repair::Changes::default(), 0, 0)
        .unwrap();
    let s = measure(&[m]).unwrap();
    assert_eq!(s["boundary_edges"], 6);
    assert_eq!(s["components"], 2);
}
#[test]
fn reject_nonmanifold_and_invalid_lods() {
    let mut mesh = damaged();
    mesh.faces.push([0, 1, 6]);
    assert!(mesh
        .repair(&mut Stats::default(), &mut repair::Changes::default(), 0, 0)
        .is_err());
    for s in ["0.5,0.5", "0.3,0.7", "-1", "0", "1.1", "NaN", ""] {
        assert!(levels(Some(s)).is_err());
    }
}
#[test]
fn fused_glb_preserves_labels_and_embedded_materials() {
    let recipe = json!({"metres_per_unit":1,"parts":[
        {"name":"body","kind":"oval","material":"Marble","params":{"steps":4,"segments":32,"radii":[0.6,0.55,0.8]}},
        {"name":"eye","kind":"oval","material":"Marble","attach":{"parent":"body","uv":[0,0.5]},
            "params":{"steps":4,"segments":32,"radii":[0.28,0.29,0.3]}}],
        "fusion":{"parts":["body","eye"],"cell_m":0.05,"radius_m":0.14,
        "tint":{"color":[0.05,0.02,0.01],"weights":{"eye":1}}}});
    let glb = geometry::model(&recipe).unwrap();
    let buf = geometry::Buffer::parse(&glb).unwrap();
    let mut meshes = glb::decode(&buf).unwrap();
    let m = &mut meshes[0];
    m.repair(&mut Stats::default(), &mut repair::Changes::default(), 0, 0)
        .unwrap();
    let goal = m.faces.len() / 2;
    let mut quadrics = m.quadrics();
    m.simplify(&mut quadrics, goal);
    assert!(m.faces.len() <= goal + 1);
    assert_eq!(measure(&meshes).unwrap()["boundary_edges"], 0);
    let output = glb::encode(&buf, &meshes).unwrap();
    assert!(output.len() < glb.len());
    let after = geometry::Buffer::parse(&output).unwrap();
    assert_eq!(after.doc["materials"], buf.doc["materials"]);
    assert!(after.doc["extras"]["tuligo_fusion"].is_null());
    let decoded = glb::decode(&after).unwrap();
    let labels = &decoded[0].attrs["_TULIGO_PART"].data;
    assert!(labels.contains(&0.) && labels.contains(&1.));
    assert!(geometry::proof_mesh(&output).is_ok());
}
