use super::*;

#[test]
fn coordinates_and_north_first_dem() {
    let f = Frame::new([-0.001, -0.001, 0.001, 0.001], -31.).unwrap();
    let ll = P::new(0.00055, -0.00046);
    let v = f.transform.transform_point3(f.enu(f.xy(ll), 42.));
    assert!((v.x - 6378147.9995).abs() < 0.001);
    assert!((v.y - 61.2258).abs() < 0.002);
    assert!((v.z + 50.8643).abs() < 0.002);
    let text="ncols 2 nrows 2 xllcenter -0.001 yllcenter -0.001 cellsize 0.002 NODATA_value -9999\n11 13\n5 7";
    let dem = Dem::parse(text, &f).unwrap();
    assert!((dem.sample(&f, f.half) - 13.).abs() < 1e-8);
    assert_eq!(dem.sample(&f, P::ZERO), 9.);
    assert!(Dem::parse(&text.replace("11 13", "11 -9999"), &f).is_err());
    assert!(Dem::parse(&text.replace("0.002", "0.0001"), &f).is_err());
    assert!(Frame::new([0., 30., 0., 34.], 0.).is_err());
}

#[test]
fn road_crown_blends_into_terrain_across_tile_seams() {
    let f = Frame::new([-0.001, -0.001, 0.001, 0.001], 0.).unwrap();
    let mut dem = Dem::parse(
        "ncols 2 nrows 2 xllcenter -0.001 yllcenter -0.001 cellsize 0.002\n4 4\n16 16",
        &f,
    )
    .unwrap();
    let mut doc = json!({"elements":[
        {"type":"way","id":1,"tags":{"highway":"primary","width":"20"},
         "geometry":[{"lon":-0.001,"lat":0.},{"lon":0.,"lat":0.},{"lon":0.001,"lat":0.}]}
    ]});
    let (roads, _) = osm::read(&doc, &f, &dem).unwrap();
    dem.roads = Some(grade::Corridors::new(&doc, &roads, &f, &dem, 5.));
    let left = Grid::new(&f, &dem, P::new(-50., -50.), P::new(0., 50.), 20);
    let right = Grid::new(&f, &dem, P::new(0., -50.), P::new(50., 50.), 20);
    for k in -10i32..=10 {
        let p = P::new(0., k as f64 * 5.);
        assert_eq!(left.height(p), right.height(p));
        if k.abs() >= 8 {
            assert_eq!(left.height(p), dem.sample(&f, p));
        }
    }
    assert!((left.height(P::ZERO) - 10.).abs() < 1e-8);
    for side in [-10., 10.] {
        assert!((right.height(P::new(0., side)) - 9.925).abs() < 1e-8);
    }
    doc["elements"][0]["tags"]["bridge"] = json!("yes");
    let bridge = grade::Corridors::new(&doc, &roads, &f, &dem, 5.);
    assert_eq!(bridge.height(P::ZERO, 9.), 9.);
}

#[test]
fn exclusive_exports_lod_and_incremental_repair() {
    let dir = std::env::temp_dir().join(format!(
        "tuligo-geo-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let file = |s: &str| dir.join(s).to_str().unwrap().to_owned();
    let call = |name: &str, more: &[&str]| {
        let mut args = vec![file("plan.json"), file(name)];
        args.extend(more.iter().map(|s| s.to_string()));
        super::super::run("geo", &args)
    };
    let plan = json!({"osm":"osm.json","dem":"test.asc","bounds":[0.,0.,0.002,0.002],"tile_size_m":130,"terrain_step_m":20});
    save_json(&dir.join("plan.json"), &plan).unwrap();
    save(
        file("test.asc"),
        b"ncols 2 nrows 2 xllcorner 0 yllcorner 0 cellsize 0.001\n10 11 3 4",
    )
    .unwrap();
    let mut map = json!({"elements":[
        {"type":"node","id":1,"lon":0.0001,"lat":0.0001,"tags":{"natural":"tree"}},
        {"type":"node","id":2,"lon":0.0007,"lat":0.0001},
        {"type":"node","id":3,"lon":0.0007,"lat":0.0007},
        {"type":"node","id":4,"lon":0.0001,"lat":0.0007},
        {"type":"way","id":10,"nodes":[1,2,3,4,1],"tags":{"building":"yes","height":"30 ft"}},
        {"type":"way","id":11,"tags":{"highway":"primary"},"geometry":[{"lon":-0.001,"lat":0.001},{"lon":0.003,"lat":0.001}]},
        {"type":"way","id":12,"nodes":[1,2,3]},
        {"type":"way","id":13,"nodes":[1,4,3]},
        {"type":"way","id":14,"geometry":[{"lon":0.0002,"lat":0.0002},{"lon":0.0003,"lat":0.0002},{"lon":0.0003,"lat":0.0003},{"lon":0.0002,"lat":0.0002}]},
        {"type":"relation","id":20,"members":[{"type":"way","ref":12,"role":"outer"},{"type":"way","ref":13,"role":"outer"},{"type":"way","ref":14,"role":"inner"}],"tags":{"type":"multipolygon","natural":"water"}}
    ]});
    save_json(&dir.join("osm.json"), &map).unwrap();
    let dry = call("tiles", &["--check", "--format", "cesium"]).unwrap();
    assert_eq!(dry["format"], "3dtiles");
    assert_eq!(dry["checked_only"], true);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
    let one = call("one.glb", &[]).unwrap();
    assert_eq!(one["counts"]["tagged_height"], 1);
    assert_eq!(one["counts"]["water_areas"], 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
    let data = fs::read(file("one.glb")).unwrap();
    let (doc, _) = geometry::document(&data).unwrap();
    assert!((doc["extras"]["buildings"][0]["height_m"].as_f64().unwrap() - 9.144).abs() < 1e-6);
    assert!(call("one.glb", &[]).is_err());
    assert!(call("two.glb", &["--format", "3dtiles"]).is_err());
    assert!(call("multi", &["--format", "3dtiles", "--format", "glb"]).is_err());
    let base = call("tiles", &["--format", "3dtiles"]).unwrap();
    assert_eq!(dry["chunks"], base["chunks"]);
    assert_eq!(dry["counts"], base["counts"]);
    assert_eq!(base["chunks"], 5);
    assert_eq!(fs::read_dir(file("tiles")).unwrap().count(), 6);
    let index = load(&file("tiles/tileset.json")).unwrap();
    assert_eq!(index["extras"]["geo"]["road_profile"], "smooth-v1");
    assert_eq!(index["asset"]["version"], "1.1");
    assert_eq!(index["root"]["children"][0]["geometricError"], 0.);
    let old = file("tiles");
    let flags = ["--format", "cesium", "--previous", &old];
    assert_eq!(call("same", &flags).unwrap()["reused"], 5);
    let mut graded = plan.clone();
    graded["road_profile"] = json!("smooth");
    fs::write(file("plan.json"), graded.to_string()).unwrap();
    assert_eq!(call("graded", &flags).unwrap()["reused"], 5);
    assert_eq!(
        call(
            "copy-graded",
            &["--format", "3dtiles", "--previous", &file("graded")]
        )
        .unwrap()["reused"],
        5
    );
    let grade_glb = call("graded.glb", &[]).unwrap();
    assert_eq!(grade_glb["format"], "glb");
    assert_eq!(fs::read(file("graded.glb")).unwrap(), data);
    graded["road_profile"] = json!("drape");
    fs::write(file("plan.json"), graded.to_string()).unwrap();
    assert_eq!(call("draped", &flags).unwrap()["reused"], 0);
    let draped = load(&file("draped/tileset.json")).unwrap();
    assert!(draped["extras"]["geo"]["road_profile"].is_null());
    graded["road_profile"] = json!("unsupported");
    fs::write(file("plan.json"), graded.to_string()).unwrap();
    assert!(call("invalid-road.glb", &[]).is_err());
    let mut styled = plan.clone();
    styled["facade"] = json!("midtown");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert_eq!(call("enhanced", &flags).unwrap()["reused"], 1);
    let tile = fs::read(file("enhanced/1-0-0.glb")).unwrap();
    let (enhanced, _) = geometry::document(&tile).unwrap();
    assert_eq!(enhanced["extras"]["facade"], "midtown-v2");
    assert!(enhanced["extras"]["buildings"][0]["inferred_facade"].is_number());
    assert_eq!(
        enhanced["extras"]["buildings"][0]["height_m"],
        doc["extras"]["buildings"][0]["height_m"]
    );
    assert_eq!(
        call(
            "again",
            &["--format", "3dtiles", "--previous", &file("enhanced")]
        )
        .unwrap()["reused"],
        5
    );
    styled["facade_detail"] = json!({"center":[0.0001,0.0004],"radius_m":10,"rows":2});
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    let detailed = call(
        "detail",
        &["--format", "3dtiles", "--previous", &file("enhanced")],
    )
    .unwrap();
    assert_eq!(detailed["reused"], 4);
    let detail_tile = fs::read(file("detail/1-0-0.glb")).unwrap();
    let (meta, _) = geometry::document(&detail_tile).unwrap();
    assert!(meta["extras"]["inferred_trim_pieces"].as_u64().unwrap() > 0);
    assert_eq!(
        meta["extras"]["buildings"][0]["height_m"],
        enhanced["extras"]["buildings"][0]["height_m"]
    );
    assert!(detailed["triangles"].as_u64().unwrap() > one["triangles"].as_u64().unwrap());
    styled["facade_detail"]["mode"] = json!("openings");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    let retile = |name: &str, prev: &str| {
        call(name, &["--format", "3dtiles", "--previous", &file(prev)]).unwrap()
    };
    assert_eq!(retile("cuts", "detail")["reused"], 4);
    let cut = fs::read(file("cuts/1-0-0.glb")).unwrap();
    let (meta, _) = geometry::document(&cut).unwrap();
    let stats = &meta["extras"]["facade_openings"];
    assert!(stats["windows"].as_u64().unwrap() > 0);
    assert_eq!(stats["shell"], 0);
    assert_eq!(retile("cuts-same", "cuts")["reused"], 5);
    styled["facade_detail"]["mode"] = json!("auto");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert!(call("missing-view.glb", &[]).is_err());
    styled["facade_detail"]["view"] =
        json!({"eye_m":[-120.,-66.,11.],"target_m":[-95.,-66.,11.],"width":960,"height":600});
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert_eq!(retile("autolod", "cuts")["reused"], 4);
    let auto = fs::read(file("autolod/1-0-0.glb")).unwrap();
    let (meta, _) = geometry::document(&auto).unwrap();
    assert!(meta["extras"]["facade_openings"]["full"].as_u64().unwrap() > 0);
    styled["facade_detail"]["view"]["eye_m"] = json!([-1100., -66., 11.]);
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert_eq!(retile("far", "autolod")["reused"], 4);
    let far = fs::read(file("far/1-0-0.glb")).unwrap();
    let (meta, _) = geometry::document(&far).unwrap();
    assert_eq!(meta["extras"]["facade_openings"]["atlas"], stats["full"]);
    assert_eq!(meta["extras"]["facade_openings"]["windows"], 0);
    styled["facade_detail"]["radius_m"] = json!(0);
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert!(call("bad-radius.glb", &[]).is_err());
    styled.as_object_mut().unwrap().remove("facade_detail");
    styled["trees"] = json!("canopy");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    let forest = call(
        "forest",
        &["--format", "3dtiles", "--previous", &file("enhanced")],
    )
    .unwrap();
    // Just the root and the leaf containing the tree need a new mesh.
    assert_eq!(forest["reused"], 3);
    for (name, lod) in [("0-0-0", 1), ("1-0-0", 0)] {
        let glb = fs::read(file(&format!("forest/{name}.glb"))).unwrap();
        let end = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let tile: Value = serde_json::from_slice(&glb[20..end]).unwrap();
        assert_eq!(tile["extras"]["trees"]["lod"], lod);
        assert_eq!(tile["extensionsRequired"][0], "EXT_mesh_gpu_instancing");
        let node = tile["nodes"].as_array().unwrap().last().unwrap();
        assert_eq!(node["extras"]["osm_ids"], json!([1]));
        let a = &node["extensions"]["EXT_mesh_gpu_instancing"]["attributes"];
        for key in ["TRANSLATION", "ROTATION", "SCALE"] {
            assert_eq!(
                tile["accessors"][a[key].as_u64().unwrap() as usize]["count"],
                1
            );
        }
        let image = tile["images"].as_array().unwrap().last().unwrap()["uri"]
            .as_str()
            .unwrap();
        assert!(dir.join("forest").join(image).is_file());
    }
    assert_eq!(
        call(
            "cached-forest",
            &["--format", "3dtiles", "--previous", &file("forest")]
        )
        .unwrap()["reused"],
        5
    );
    let glb = call("forest.glb", &[]).unwrap();
    let bytes = fs::read(file("forest.glb")).unwrap();
    let (tree_doc, _) = geometry::document(&bytes).unwrap();
    assert_eq!(glb["bytes"], bytes.len());
    assert!(tree_doc["images"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v.get("bufferView").is_some()));
    assert!(tree_doc["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["name"] == "Tree 1"));
    let stem = tree_doc["materials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Stem")
        .unwrap();
    let t = stem["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        .as_u64()
        .unwrap() as usize;
    let source = tree_doc["textures"][t]["source"].as_u64().unwrap() as usize;
    assert_eq!(tree_doc["images"][source]["mimeType"], "image/jpeg");
    styled["tree_sun_enu"] = json!([0.48, 0.64, 1.3]);
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    let shade = call(
        "shade",
        &["--format", "3dtiles", "--previous", &file("forest")],
    )
    .unwrap();
    assert_eq!(shade["reused"], 4);
    assert_eq!(shade["triangles"], forest["triangles"]);
    call("shade.glb", &[]).unwrap();
    let shaded = fs::read(file("shade.glb")).unwrap();
    let (d, bin) = geometry::document(&shaded).unwrap();
    let tex = d["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        .as_u64()
        .unwrap() as usize;
    let src = d["textures"][tex]["source"].as_u64().unwrap() as usize;
    let view = &d["bufferViews"][d["images"][src]["bufferView"].as_u64().unwrap() as usize];
    let start = view["byteOffset"].as_u64().unwrap() as usize;
    let stop = start + view["byteLength"].as_u64().unwrap() as usize;
    let mask = image::load_from_memory(&bin[start..stop])
        .unwrap()
        .into_luma8();
    assert!(mask.as_raw().iter().any(|&p| p < 200));
    assert!(mask.as_raw().contains(&255));
    styled["tree_sun_enu"] = json!([1., 0., 0.]);
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert!(call("bad-sun.glb", &[]).is_err());
    styled.as_object_mut().unwrap().remove("tree_sun_enu");
    styled["trees"] = json!("invalid");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert!(call("invalid.glb", &[]).is_err());
    styled["trees"] = json!("simple");
    styled["facade"] = json!("invalid");
    fs::write(file("plan.json"), styled.to_string()).unwrap();
    assert!(call("invalid.glb", &[]).is_err());
    fs::write(file("plan.json"), plan.to_string()).unwrap();
    map["elements"][4]["tags"]["height"] = json!("45");
    fs::write(file("osm.json"), map.to_string()).unwrap();
    assert_eq!(call("update", &flags).unwrap()["reused"], 3);
    fs::write(file("tiles/1-1-1.glb"), b"bad").unwrap();
    assert_eq!(call("repair", &flags).unwrap()["reused"], 2);
    assert_eq!(
        fs::read(file("repair/1-1-1.glb")).unwrap(),
        fs::read(file("same/1-1-1.glb")).unwrap()
    );
    for entry in fs::read_dir(file("update")).unwrap() {
        let name = entry.unwrap().file_name();
        assert_eq!(
            fs::read(dir.join("repair").join(&name)).unwrap(),
            fs::read(dir.join("update").join(&name)).unwrap()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}
