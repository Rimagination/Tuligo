//! A city still binds projection to both mesh detail and the traced camera.
//! Geometry can be reused across lighting, sampling and post-processing changes.
use super::*;
use crate::native::{direction, render};

fn prepare(opt: &Options, mut project: Value) -> Result<(Value, Value)> {
    for key in project.as_object().ok_or("Expected a city project")?.keys() {
        if !matches!(
            key.as_str(),
            "geo" | "shot" | "look" | "art" | "width" | "height" | "spp" | "grade"
        ) {
            return Err(format!("Unknown city field {key}"));
        }
    }
    let w = opt.int("width", &project, 960, 8192)?;
    let h = opt.int("height", &project, 600, 8192)?;
    let spp = opt.int("spp", &project, 32, 4096)?;
    if w < 64 || h < 64 || w * h > 40_000_000 {
        return Err("Use 64..8192 pixels per axis, <=40 MP".into());
    }
    let mut geo = project["geo"].take();
    let map = geo.as_object_mut().ok_or("Expected geo settings")?;
    map.entry("facade").or_insert(json!("midtown"));
    let mut shot = project["shot"].take();
    let camera = shot
        .as_object_mut()
        .ok_or("Expected shot with eye_m and target_m")?;
    for k in camera.keys() {
        if !matches!(
            k.as_str(),
            "eye_m"
                | "target_m"
                | "lens_mm"
                | "sensor_mm"
                | "azimuth_deg"
                | "elevation_deg"
                | "focus_m"
                | "f_stop"
        ) {
            return Err(format!("Unsupported city camera property {k}"));
        }
    }
    let look = opt
        .value("look")
        .map(Some)
        .or_else(|| project.get("look").map(Value::as_str));
    let (azimuth, elevation, mut art) = match look {
        None | Some(Some("day")) => (
            120,
            32,
            json!({"exposure":0.9,"direct":7,"fill":1.5,"haze":0.0001,"bloom":0.025,"sky":1,"sun_angle":1.4}),
        ),
        Some(Some("late")) => (
            142,
            16,
            json!({"exposure":0.87,"direct":6.4,"fill":1.1,"warmth":0.91,"haze":0.00026,"bloom":0.045,"sky":1,"sun_angle":1.1}),
        ),
        _ => return Err("Choose look day or late".into()),
    };
    camera.entry("azimuth_deg").or_insert(json!(azimuth));
    camera.entry("elevation_deg").or_insert(json!(elevation));
    camera.entry("lens_mm").or_insert(json!(35));
    let shot = direction::camera(&json!({"shot":shot}), [[0.; 3]; 2], h as f64 / w as f64)?;
    art["glb_materials"] = json!(true);
    if let Some(settings) = project.get("art") {
        art.as_object_mut()
            .unwrap()
            .extend(settings.as_object().ok_or("Expected art object")?.clone());
    }
    if geo["facade"] == "midtown" {
        let bounds: [f64; 4] = serde_json::from_value(geo["bounds"].clone())
            .map_err(|_| "Set geo.bounds to [west,south,east,north]")?;
        let frame = Frame::new(bounds, 0.)?;
        let eye = P::new(
            shot["eye_m"][0].as_f64().unwrap(),
            shot["eye_m"][1].as_f64().unwrap(),
        );
        let detail = geo
            .as_object_mut()
            .unwrap()
            .entry("facade_detail")
            .or_insert(json!({}))
            .as_object_mut()
            .ok_or("Expected facade_detail object")?;
        if detail.contains_key("view") {
            return Err("Set the city camera once, in shot".into());
        }
        detail.entry("mode").or_insert(json!("auto"));
        detail.entry("radius_m").or_insert(json!(60));
        detail.entry("rows").or_insert(json!(8));
        detail.entry("center").or_insert(json!(frame
            .ll(eye.clamp(-frame.half, frame.half))
            .to_array()));
        if detail["mode"] == "auto" {
            detail.insert(
                "view".into(),
                json!({"eye_m":shot["eye_m"],"target_m":shot["target_m"],
                "lens_mm":shot["lens_mm"],"sensor_mm":shot["sensor_mm"],"width":w,"height":h}),
            );
        }
    }
    let mut job = json!({"shot":shot,"art":art,"width":w,"height":h,"spp":spp,"floor":false});
    if let Some(grade) = project.get("grade") {
        job["grade"] = grade.clone()
    }
    Ok((geo, job))
}

fn fingerprint(base: &Path, geo: &Value) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"city-glb-v2");
    hash.update(geo.to_string());
    let path = |k: &str| -> Result<PathBuf> {
        Ok(base.join(
            geo[k]
                .as_str()
                .ok_or_else(|| format!("Expected path for {k}"))?,
        ))
    };
    let mut files = vec![path("osm")?, path("dem")?];
    if geo.get("street_materials").is_some() {
        hash.update(street::VERSION);
        let dir = path("street_materials")?;
        files.extend(street::FILES.map(|name| dir.join(name)));
    }
    if geo.get("facade_library").is_some() {
        let dir = path("facade_library")?;
        files.extend(atlas::FILES.map(|name| dir.join(name)));
    }
    for file in files {
        let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        hash.update(Sha256::digest(bytes));
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn cached(previous: &Path, key: &str) -> Result<Option<(Vec<u8>, Value)>> {
    let meta = parse(
        &fs::read(previous.join("model.json"))
            .map_err(|e| format!("Expected previous city model.json: {e}"))?,
    )?;
    if meta["input"] != key {
        return Ok(None);
    }
    let Ok(bytes) = fs::read(previous.join("city.glb")) else {
        return Ok(None);
    };
    if meta["sha256"] != format!("{:x}", Sha256::digest(&bytes)) {
        return Ok(None);
    }
    Ok(Some((bytes, meta)))
}
pub(in crate::native) fn run(opt: &Options) -> Result<Value> {
    let start = Instant::now();
    let base = render::origin(&opt.paths[0])?;
    let out = Path::new(&opt.paths[1]);
    let (geo, mut job) = prepare(opt, load(&opt.paths[0])?)?;
    let model = out.join("city.glb");
    let mut options = Options {
        paths: vec![opt.paths[0].clone(), model.to_string_lossy().into_owned()],
        ..Default::default()
    };
    if opt.has("check") {
        render::check_city_settings(&mut job, &base, opt)?;
        // A new city only needs to read the map and DEM once in a preflight.
        let hit = if let Some(dir) = opt.value("previous") {
            cached(Path::new(dir), &fingerprint(&base, &geo)?)?.is_some()
        } else {
            false
        };
        options.flags.insert("check".into(), "true".into());
        let mut plan = build(&options, geo)?;
        plan["scope"] = json!("city");
        plan["cache_hit"] = json!(hit);
        plan["frames"] = json!(1);
        let mut samples = 1u64;
        for key in ["width", "height", "spp"] {
            samples *= job[key].as_u64().unwrap();
            plan[key] = job[key].clone();
        }
        plan["pixel_samples"] = json!(samples);
        return Ok(plan);
    }
    let key = fingerprint(&base, &geo)?;
    let hit = opt
        .value("previous")
        .map(|dir| cached(Path::new(dir), &key))
        .transpose()?
        .flatten();
    fs::create_dir(out).map_err(|e| format!("Use a new city folder {}: {e}", out.display()))?;
    let reused = hit.is_some();
    let meta = if let Some((bytes, meta)) = hit {
        save(&model, &bytes)?;
        meta
    } else {
        let report = build(&options, geo)?;
        let hash = Sha256::digest(fs::read(&model).map_err(error)?);
        json!({"input":key,"sha256":format!("{hash:x}"),"bytes":report["bytes"],"triangles":report["triangles"],"area_km2":report["area_km2"],"counts":report["counts"]})
    };
    save_json(&out.join("model.json"), &meta)?;
    let model_s = start.elapsed().as_secs_f64();
    let mut trace = opt.clone();
    trace.flags.remove("previous");
    trace.flags.remove("look");
    trace.flags.insert("stream-glb".into(), "true".into());
    trace.paths[1] = out.join("render").to_string_lossy().into_owned();
    job["glb"] = json!(model.canonicalize().map_err(error)?);
    let render = render::execute(job, &base, &trace, &[])?;
    let report = json!({"model":meta,"reused":reused,"model_s":model_s,"render_s":render["elapsed_s"],
        "elapsed_s":start.elapsed().as_secs_f64(),"glb":model,"png":out.join("render/frames/000000.png"),
        "render":render,"delivery_allowed":false});
    save_json(&out.join("city.json"), &report)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_controls_detail_but_lighting_does_not() {
        let mut plan = json!({
            "geo":{"bounds":[-0.01,-0.01,0.01,0.01]},
            "shot":{"eye_m":[10,12,4],"target_m":[0,0,6],"lens_mm":34}
        });
        let opt = Options::default();
        let (geo, job) = prepare(&opt, plan.clone()).unwrap();
        let detail = &geo["facade_detail"];
        let frame = Frame::new([-0.01, -0.01, 0.01, 0.01], 0.).unwrap();
        facade::Relief::read(detail, &frame).unwrap();
        assert_eq!(detail["view"]["lens_mm"], job["shot"]["lens_mm"]);
        assert_eq!(detail["view"]["width"], job["width"]);
        plan["spp"] = json!(64);
        let sunset = Options::parse("city", &["--look".into(), "late".into()]).unwrap();
        let (again, late) = prepare(&sunset, plan.clone()).unwrap();
        assert_eq!(geo, again);
        assert_ne!(job["shot"]["azimuth_deg"], late["shot"]["azimuth_deg"]);
        plan["width"] = json!(1280);
        assert_ne!(geo, prepare(&opt, plan.clone()).unwrap().0);
        plan["geo"]["facade_detail"] = json!({"view":{}});
        assert!(prepare(&opt, plan).is_err());
    }

    #[test]
    fn cached_mesh_validates_inputs_and_glb() {
        let dir = std::env::temp_dir().join(format!("tuligo-city-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for file in ["osm", "dem"]
            .into_iter()
            .chain(atlas::FILES)
            .chain(street::FILES)
        {
            save(dir.join(file), file.as_bytes()).unwrap();
        }
        let plan = json!({"osm":"osm","dem":"dem","facade_library":"."});
        let key = fingerprint(&dir, &plan).unwrap();
        let bytes = b"model";
        save(dir.join("city.glb"), bytes).unwrap();
        let meta = json!({"input":key,"sha256":format!("{:x}",Sha256::digest(bytes))});
        save_json(&dir.join("model.json"), &meta).unwrap();
        assert!(cached(&dir, &key).unwrap().is_some());
        let mut surfaces = plan.clone();
        surfaces["street_materials"] = json!(".");
        let surface_key = fingerprint(&dir, &surfaces).unwrap();
        assert_ne!(surface_key, key);
        fs::write(dir.join(street::FILES[1]), b"replacement").unwrap();
        assert_ne!(surface_key, fingerprint(&dir, &surfaces).unwrap());
        assert_eq!(fingerprint(&dir, &plan).unwrap(), key);
        fs::write(dir.join("lobby.jpg"), b"changed").unwrap();
        assert!(cached(&dir, &fingerprint(&dir, &plan).unwrap())
            .unwrap()
            .is_none());
        fs::write(dir.join("city.glb"), b"wrong").unwrap();
        assert!(cached(&dir, &key).unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
