use super::*;
use image::{GrayImage, Luma, Rgba, RgbaImage};

fn tmp() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "tuligo-fit-{}-{}",
        std::process::id(),
        rand::random::<u64>()
    ));
    fs::create_dir(&p).unwrap();
    p
}
fn seed() -> Value {
    json!({"metres_per_unit":1,"parts":[{"name":"body","kind":"oval","material":"Marble",
        "params":{"radii":[0.45,0.45,0.6],"segments":48,"steps":6}}]})
}
fn radius(axis: usize) -> Value {
    json!({"part":"body","path":["params","radii",axis],"min":0.3,"max":0.8,"step":0.15})
}
fn camera(eye: [f64; 3]) -> Value {
    json!({"eye_m":eye,"target_m":[0,0,0],"lens_mm":36,"sensor_mm":36})
}

#[test]
fn two_calibrated_views_improve_and_holdout_cannot_drive_search() {
    let root = tmp();
    let shot = camera([0., -4., 0.]);
    let seed_path = root.join("seed.json");
    save_json(&seed_path, &seed()).unwrap();
    let source = fs::read(&seed_path).unwrap();
    // Independent analytic silhouette of a sphere of radius 0.6 at depth 4.
    let radius_px = 192. * 0.6 / (4f64.powi(2) - 0.6f64.powi(2)).sqrt();
    let circle = |x: u32, y: u32| (x as f64 - 95.5).hypot(y as f64 - 95.5) < radius_px;
    let front = GrayImage::from_fn(192, 192, |x, y| Luma([if circle(x, y) { 255 } else { 0 }]));
    let side = RgbaImage::from_fn(192, 192, |x, y| {
        Rgba([128, 128, 128, if circle(x, y) { 255 } else { 0 }])
    });
    let holdout = GrayImage::from_fn(192, 192, |x, y| {
        Luma([if (x as f64 - 95.5).hypot(y as f64 - 95.5) < 23. {
            0
        } else {
            255
        }])
    });
    front.save(root.join("front.png")).unwrap();
    side.save(root.join("side.png")).unwrap();
    holdout.save(root.join("test.png")).unwrap();
    let plan = json!({"recipe":"seed.json","adjust":[radius(0),radius(1)],"rounds":1,
        "views":[{"name":"front","mask":"front.png","shot":shot,"min_iou":0.96,
            "foreground":[[96,96]],"background":[[1,1]],
            "landmarks":[{"part":"body","xy":[96,96],"tol_px":1}],
            "visible":[{"part":"body","xy":[96,96]}],
            "regions":[{"id":"rightmost","box_xyxy":[104,84,150,108],"edge":"right","max_error_px":1}]},
            {"name":"right","image":"side.png","mode":"alpha","shot":camera([4.,0.,0.]),"min_iou":0.96},
            {"name":"unseen","mask":"test.png","mode":"dark","shot":camera([0.,4.,0.]),"min_iou":0.99,"holdout":true}]});
    let path = root.join("plan.json");
    save_json(&path, &plan).unwrap();
    let out = root.join("out");
    let report = execute(&path, &out).unwrap();
    assert_eq!(report["moves"], 2);
    assert_eq!(report["optimization"]["fallback"], "named_probes");
    for v in &report["views"].as_array().unwrap()[..2] {
        assert!(number(&v["after"]["iou"]).unwrap() > 0.97);
        assert!(number(&v["after"]["iou"]).unwrap() > number(&v["before"]["iou"]).unwrap() + 0.18);
        assert_eq!(v["after"]["failures"], json!([]));
    }
    assert_eq!(report["holdout"]["views"], 1);
    assert_eq!(report["review_required"], true);
    assert_eq!(report["views"][0]["after"]["visible"][0]["actual"], "body");
    assert_eq!(report["views"][0]["reference"]["shot"], shot);
    assert_eq!(fs::read(&seed_path).unwrap(), source);
    let selected = parse(&fs::read(out.join("recipe.json")).unwrap()).unwrap();
    assert_eq!(
        selected["parts"][0]["params"]["radii"],
        json!([0.6, 0.6, 0.6])
    );
    assert_eq!(
        fs::read(out.join("model.glb")).unwrap(),
        geometry::model(&selected).unwrap()
    );
    assert!(image::open(out.join("view-1.png")).is_ok());
    assert!(execute(&path, &out).is_err());
}

#[test]
fn invalid_paths_discrete_fields_and_unbounded_values_are_rejected() {
    let mut spec = radius(0);
    let test = |cfg: Value| assert!(input::slots(&cfg, &seed()).is_err());
    test(json!({"adjust":[spec,spec]}));
    for key in [
        json!(["params", "segments"]),
        json!(["name"]),
        json!(["params", "radii", 8]),
        json!(["params", "radii", "0"]),
    ] {
        spec["path"] = key;
        test(json!({"adjust":[spec]}));
    }
    spec = radius(0);
    spec["min"] = json!(0.5);
    test(json!({"adjust":[spec]}));
    spec = radius(0);
    spec["step"] = json!(0);
    test(json!({"adjust":[spec]}));
}

#[test]
fn disjoint_initial_mask_can_recover_without_moving_camera() {
    let root = tmp();
    let mut recipe = seed();
    recipe["parts"][0]["params"]["radii"] = json!([0.18, 0.18, 0.18]);
    recipe["parts"][0]["origin"] = json!([-1.2, 0, 0]);
    GrayImage::from_fn(128, 128, |x, y| {
        Luma([if (x as f64 - 63.5).hypot(y as f64 - 63.5) < 5.77 {
            12
        } else {
            244
        }])
    })
    .save(root.join("target.png"))
    .unwrap();
    let plan = json!({"recipe":recipe,"views":[{"image":"target.png","shot":camera([0.,-4.,0.]),"min_iou":0.95}],
        "rounds":6,"adjust":[{"part":"body","path":["origin",0],"min":-1.2,"max":0.0,"step":0.3}]});
    let file = root.join("plan.json");
    save_json(&file, &plan).unwrap();
    let result = execute(&file, &root.join("study")).unwrap();
    assert_eq!(result["training"]["before_iou"], 0.);
    assert!(number(&result["training"]["after_iou"]).unwrap() > 0.95);
    assert_eq!(result["views"][0]["reference"]["mode"], "border");
    assert_eq!(result["review_required"], false);
    let mut holdout = plan["views"][0].clone();
    holdout["holdout"] = json!(true);
    assert!(input::views(&json!({"views":[plan["views"][0],holdout]}), &root).is_err());
}

#[test]
fn legacy_mask_is_locked_and_geometry_constraints_limit_motion() {
    let root = tmp();
    let dir = root.join("view");
    fs::create_dir(&dir).unwrap();
    GrayImage::from_fn(96, 96, |x, y| {
        Luma([if (x as f64 - 47.5).hypot(y as f64 - 47.5) < 15. {
            255
        } else {
            0
        }])
    })
    .save(dir.join("mask.png"))
    .unwrap();
    let hash = input::digest(&fs::read(dir.join("mask.png")).unwrap());
    save_json(
        &dir.join("reference.json"),
        &json!({"shot":camera([0.,-4.,0.]),"size":[96,96],"mask_sha256":hash}),
    )
    .unwrap();
    let plan = json!({"recipe":seed(),"adjust":[radius(0)],"rounds":2,"views":[{"reference":"view"}],
        "rules":{"metres_per_unit":1,"rules":[{"id":"width","kind":"size","mesh":"body","source":"drawing","xyz_m":[0.9,null,null],"tol_m":0.0001}]}});
    save_json(&root.join("plan.json"), &plan).unwrap();
    let result = execute(&root.join("plan.json"), &root.join("output")).unwrap();
    assert_eq!(result["moves"], 0);
    assert_eq!(result["geometry_passed"], true);
    assert_eq!(result["optimization"]["fallback"], "geometry_rules");
    let mut conflict = plan.clone();
    conflict["views"][0]["shot"] = camera([4., 0., 0.]);
    assert!(input::views(&conflict, &root).is_err());
    fs::write(
        dir.join("mask.png"),
        fs::read(root.join("output/view-1.png")).unwrap(),
    )
    .unwrap();
    assert!(input::views(&plan, &root).is_err());
}

#[test]
fn overlapping_layers_and_pyramid_match_full_search() {
    let root = tmp();
    let mut recipe = seed();
    recipe["parts"][0]["origin"] = json!([-0.36, 0., 0.]);
    let mut second = recipe["parts"][0].clone();
    second["name"] = json!("right");
    second["origin"] = json!([0.36, 0., 0.]);
    recipe["parts"].as_array_mut().unwrap().extend([
        second,
        json!({"name":"fixed","kind":"oval","origin":[0.,0.,-0.55],"material":"Marble","params":{"radii":[0.3,0.3,0.2]}})
    ]);
    // Independent target from two overlapping spheres. Odd dimensions and
    // shifted centres exercise the coarse-camera pixel phase.
    let (w, h) = (325, 263);
    let front = GrayImage::from_fn(w, h, |x, y| {
        let (u, v) = (
            (x as f64 + 0.5 - w as f64 / 2.) / w as f64,
            (h as f64 / 2. - y as f64 - 0.5) / w as f64,
        );
        let hit = [-0.36, 0.36].iter().any(|&a| {
            let d = 4. + a * u;
            d * d >= (16. + a * a - 0.6 * 0.6) * (1. + u * u + v * v)
        });
        Luma([if hit { 255u8 } else { 0 }])
    });
    front.save(root.join("front.png")).unwrap();
    let mut slot = radius(0);
    slot["part"] = json!("right");
    let mut plan = json!({"recipe":recipe,"views":[{"mask":"front.png","shot":camera([0.,-4.,0.])}],
        "rounds":6,"adjust":[radius(0),slot],"incremental":false});
    let file = root.join("plan.json");
    save_json(&file, &plan).unwrap();
    let full = execute(&file, &root.join("full")).unwrap();
    let mut single = plan.clone();
    single["adjust"].as_array_mut().unwrap().pop();
    let full_one = root.join("full_one.json");
    save_json(&full_one, &single).unwrap();
    let whole = execute(&full_one, &root.join("whole_one")).unwrap();
    single["incremental"] = json!(true);
    single["pyramid"] = json!([4, 2, 1]);
    let local_one = root.join("local_one.json");
    save_json(&local_one, &single).unwrap();
    let projected = execute(&local_one, &root.join("projected_one")).unwrap();
    assert_eq!(projected["model_sha256"], whole["model_sha256"]);
    assert_eq!(projected["views"], whole["views"]);
    let original = geometry::model(&plan["recipe"]).unwrap();
    let mesh = project::Mesh::read(&original, None, false).unwrap();
    let views = input::views(&plan, &root).unwrap();
    let view = &views[0];
    let mask = mesh.raster(view).unwrap().mask;
    for stride in [2, 4, 8] {
        let level = search::Reduced::new(view, stride).unwrap();
        assert_eq!(
            mesh.raster(&level.view).unwrap().mask,
            search::sample(&mask, view.w, stride)
        );
    }
    plan["incremental"] = json!(true);
    let file = root.join("local.json");
    save_json(&file, &plan).unwrap();
    let local = execute(&file, &root.join("local")).unwrap();
    assert_eq!(local["model_sha256"], full["model_sha256"]);
    assert_eq!(local["views"], full["views"]);
    assert_eq!(
        local["optimization"]["reused_parts"].as_u64().unwrap(),
        2 * local["trials"].as_u64().unwrap()
    );
    assert_eq!(local["optimization"]["whole_builds"], 0);
    plan["pyramid"] = json!([4, 2, 1]);
    let file = root.join("fast.json");
    save_json(&file, &plan).unwrap();
    let fast = execute(&file, &root.join("fast")).unwrap();
    assert_eq!(fast["model_sha256"], full["model_sha256"]);
    assert!(fast["optimization"]["screened_out"].as_u64().unwrap() > 0);
    assert_eq!(
        fast["optimization"]["full_trials"].as_u64().unwrap()
            + fast["optimization"]["screened_out"].as_u64().unwrap(),
        fast["trials"].as_u64().unwrap()
    );
    assert!(
        number(&fast["training"]["after_iou"]).unwrap()
            > number(&fast["training"]["before_iou"]).unwrap()
    );
    let history = parse(&fs::read(root.join("fast/history.json")).unwrap()).unwrap();
    assert_eq!(
        history["trials"].as_array().unwrap().last().unwrap()["stride"],
        1
    );
}

#[test]
fn pyramid_validation_and_round_budget() {
    for p in [
        json!([]),
        json!([1, 2]),
        json!([4, 4, 1]),
        json!([8, 2]),
        json!([3, 1]),
        json!(false),
    ] {
        assert!(search::Settings::parse(&json!({"pyramid":p})).is_err());
    }
    assert!(search::Settings::parse(&json!({"incremental":0})).is_err());
    let settings = search::Settings::parse(&json!({"pyramid":[4,2,1]})).unwrap();
    assert_eq!(settings.stride(1, 1), 1);
    assert_eq!(settings.stride(1, 2), 2);
    assert_eq!(settings.stride(2, 2), 1);
}
