use super::*;
fn editor() -> Editor {
    let data=geometry::model(&json!({"metres_per_unit":1,"parts":[
        {"kind":"box","name":"box","material":"Bronze","params":{"size":[2,2,2]}},
        {"kind":"cylinder","name":"post","origin":[4,0,0],"material":"Bronze","params":{"radius":0.6,"height":2,"segments":24}}
    ]})).unwrap();
    Editor::open(data).unwrap()
}
fn stack() -> Value {
    json!({"cmd":"apply","nodes":[
        {"id":"push","op":"extrude","primitive":0,"height_m":0.35,"select":{"normal":[0,0,1]}},
        {"id":"post","op":"move","primitive":"post","delta_m":[0.1,0,0]},
        {"id":"lip","op":"bevel","primitive":0,"width_m":0.15,"height_m":0.08,"select":{"normal":[0,0,1]}}
    ]})
}
#[test]
fn history_cap_counts_empty_stages_and_rejects_collapsed_export() {
    let mut e = editor();
    let collapsed = json!({"cmd":"apply","nodes":[{"op":"scale","id":"small","primitive":0,
        "factor":[0.000001,1,1],"pivot_m":[5000,0,0]}]});
    assert!(e
        .command(&collapsed, false)
        .unwrap_err()
        .contains("GLB precision"));
    for _ in 0..34 {
        e.command(&json!({"cmd":"apply","nodes":[{"op":"move","id":"offset","primitive":0,"delta_m":[1,0,0]}]}),false).unwrap();
        e.command(&json!({"cmd":"remove","id":"offset"}), false)
            .unwrap();
    }
    assert_eq!(e.summary()["undo"], 64);
}
#[test]
fn transaction_dependency_replay_and_undo() {
    let mut e = editor();
    let old = e.bytes().unwrap();
    e.command(&stack(), false).unwrap();
    let first = e.bytes().unwrap();
    assert_ne!(first, old);
    let change = json!({"cmd":"set","id":"push","params":{"height_m":0.1}});
    let summary = e.command(&change, false).unwrap();
    assert_eq!(summary["rebuilt"], json!(["push", "lip"]));
    assert_eq!(summary["cache_hits"], 1);
    let second = e.bytes().unwrap();
    let plan = e.plan();
    let mut copy = editor();
    copy.replay(&plan).unwrap();
    assert_eq!(copy.bytes().unwrap(), second);
    e.command(&json!({"cmd":"undo"}), false).unwrap();
    assert_eq!(e.bytes().unwrap(), first);
    let bad = json!({"cmd":"apply","nodes":[
        {"id":"ok","op":"move","primitive":0,"delta_m":[2,0,0]},
        {"id":"bad","op":"move","primitive":1,"select":{"vertices":[99999]},"delta_m":[1,0,0]}]});
    let state = e.summary();
    assert!(e.command(&bad, false).is_err());
    assert_eq!(state, e.summary());
    assert_eq!(e.bytes().unwrap(), first);
    e.command(&json!({"cmd":"redo"}), false).unwrap();
    assert_eq!(e.bytes().unwrap(), second);
    e.command(&json!({"cmd":"undo"}), false).unwrap();
    e.command(&json!({"cmd":"remove","id":"lip"}), false)
        .unwrap();
    assert!(e.command(&json!({"cmd":"redo"}), false).is_err());
}
#[test]
fn picks_and_splits_cross_render_seams() {
    let mut e = editor();
    let ray = json!([[0.3, 0.2, 5.], [0., 0., -1.]]);
    let plane = e
        .command(
            &json!({"cmd":"query","primitive":0,"select":{"ray":ray,"domain":"plane"}}),
            false,
        )
        .unwrap();
    assert_eq!(plane["faces"], 2);
    for domain in ["vertex", "edge", "face"] {
        let r = e
            .command(
                &json!({"cmd":"query","primitive":0,"select":{"ray":ray,"domain":domain}}),
                false,
            )
            .unwrap();
        assert!(r["vertices"].as_u64().unwrap() > 0);
    }
    e.command(&json!({"cmd":"apply","nodes":[{"id":"edge","primitive":0,"op":"subdivide","select":{"ray":ray,"domain":"edge"}}]}),false).unwrap();
    let r = e
        .command(&json!({"cmd":"query","primitive":0,"audit":true}), false)
        .unwrap();
    assert_eq!(r["faces"], 14);
    assert_eq!(r["topology"]["boundary"], 0);
    assert_eq!(r["topology"]["inconsistent_or_nonmanifold"], 0);
}
#[test]
fn through_bore_changes_genus_and_leaves_the_axis_clear() {
    let mut e = editor();
    let mut cut = json!({"cmd":"apply","nodes":[{"id":"hole","op":"bore","primitive":1,"select":{"normal":[0,0,1]},"center_m":[0,0,0],"radius_m":1.,"segments":24}]});
    assert!(e.command(&cut, false).is_err());
    cut["nodes"][0]["radius_m"] = json!(0.18);
    e.command(&cut, false).unwrap();
    let hole = json!({"cmd":"query","primitive":1,"select":{"ray":[[0,0,5],[0,0,-1]]}});
    assert!(e.command(&hole, false).is_err());
    let r = e
        .command(&json!({"cmd":"query","primitive":1,"audit":true}), false)
        .unwrap();
    assert_eq!(r["topology"]["boundary"], 0);
    assert_eq!(r["topology"]["inconsistent_or_nonmanifold"], 0);
    let data = e.bytes().unwrap();
    let mut restored = Editor::open(data).unwrap();
    assert!(restored.command(&hole, false).is_err());
}
#[test]
fn explicit_branches_only_invalidate_dependents() {
    let mut e = editor();
    e.command(
        &json!({"cmd":"apply","nodes":[
            {"id":"left","op":"move","primitive":0,"delta_m":[-1,0,0]},
            {"id":"right","input":"base","op":"move","primitive":0,"delta_m":[1,0,0]},
            {"id":"mix","input":"left","op":"mix","other":"right","primitive":0,"weight":0.5}
        ]}),
        false,
    )
    .unwrap();
    let r = e
        .command(
            &json!({"cmd":"set","id":"left","params":{"delta_m":[-2,0,0]}}),
            false,
        )
        .unwrap();
    assert_eq!(r["rebuilt"], json!(["left", "mix"]));
    assert!(e
        .command(
            &json!({"cmd":"set","id":"left","params":{"input":"mix"}}),
            false
        )
        .is_err());
    assert!(e
        .command(&json!({"cmd":"remove","id":"right"}), false)
        .is_err());
    assert!(e
        .command(&json!({"cmd":"undo","if_revision":1}), false)
        .is_err());
    assert!(e
        .command(&json!({"cmd":"export","path":"unused.glb"}), false)
        .is_err());
    let mut plan = e.plan();
    plan["source_sha256"] = json!("wrong");
    assert!(e.replay(&plan).is_err());
}
