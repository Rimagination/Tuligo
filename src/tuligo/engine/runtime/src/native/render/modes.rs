use super::*;
pub(super) fn validate(job: &Value, opt: &Options, mode: &str) -> Result<()> {
    if mode != "all" && !MODES.contains(&mode) {
        return Err(format!("Use --mode {} or all", MODES.join(", ")));
    }
    if ["video", "rig", "beats", "grade"]
        .iter()
        .any(|key| job.get(key).is_some())
        || ["study", "mp4", "bake"].iter().any(|key| opt.has(key))
    {
        return Err("Display modes require static views without animation, grade or baking".into());
    }
    if matches!(mode, "all" | "wireframe") && (opt.has("exr") || opt.has("profile")) {
        return Err(
            "Wireframe is a CPU PNG pass. Select one shaded mode for EXR or GPU profiling".into(),
        );
    }
    Ok(())
}

pub(super) fn all(mut job: Value, base: &Path, opt: &Options) -> Result<Value> {
    let mut child = opt.clone();
    // Consume stdin once, including overrides shared by all passes.
    for key in ["shot", "art"] {
        if opt.value(key) == Some("-") {
            job[key] = load("-")?;
            child.flags.remove(key);
        }
    }
    let glb = load_geometry(&job, base, opt)?;
    let report = geometry::inspect(&glb, job.get("rules"))?;
    if needs_review(&report) {
        return Ok(report);
    }
    let root = PathBuf::from(opt.paths.last().unwrap());
    fs::create_dir(&root)
        .map_err(|e| format!("Use a new output directory {}: {e}", root.display()))?;
    if !opt.has("stream-glb") {
        save(root.join("Plant.glb"), &glb)?;
    }
    child.flags.insert("stream-glb".into(), String::new());
    let mut summary = json!({"directory":root,"mode":"all","modes":MODES,"outputs":{},"delivery_allowed":false,
            "geometry_passed":report["geometry_passed"],"review_required":report["review_required"]});
    for name in MODES {
        child.flags.insert("mode".into(), name.into());
        *child.paths.last_mut().unwrap() = root.join(name).to_string_lossy().into_owned();
        let result = execute_inner(job.clone(), base, &child, &[], false, Some((&glb, &report)))?;
        summary["outputs"][name] = json!({"first_png":format!("{name}/frames/000000.png"),"frames":result["frames"],"manifest":format!("{name}/manifest.json")});
    }
    let frames = summary["outputs"]["wireframe"]["frames"]
        .as_u64()
        .ok_or("Missing frames")?;
    let mut strips = vec![];
    for i in 0..frames {
        let name = format!("comparison-{i:06}.png");
        comparison(&root, i, &root.join(&name))?;
        strips.push(name);
    }
    summary["comparisons"] = json!(strips);
    save_json(&root.join("manifest.json"), &summary)?;
    Ok(summary)
}

// Open one image at a time so memory use is independent of the number of views.
fn comparison(root: &Path, index: u64, output: &Path) -> Result<()> {
    use image::{imageops, Rgb, RgbImage};
    let mut sheet = None;
    for (column, name) in MODES.iter().enumerate() {
        let png = root.join(name).join(format!("frames/{index:06}.png"));
        let frame = image::open(png).map_err(error)?.into_rgb8();
        let scale = (480. / frame.width() as f64)
            .min(640. / frame.height() as f64)
            .min(1.);
        let w = (frame.width() as f64 * scale).round() as u32;
        let h = (frame.height() as f64 * scale).round() as u32;
        let thumb = imageops::thumbnail(&frame, w, h);
        let img = sheet.get_or_insert_with(|| {
            RgbImage::from_pixel((w + 8) * MODES.len() as u32 - 8, h, Rgb([255; 3]))
        });
        imageops::replace(img, &thumb, column as i64 * (w + 8) as i64, 0);
    }
    sheet.ok_or("No display modes")?.save(output).map_err(error)
}

pub(super) fn apply(art: &mut Value, mode: &str) -> Result<()> {
    let fields = art.as_object_mut().ok_or("Expected art object")?;
    fields.remove("clay");
    fields.remove("studio_monochrome");
    if mode == "photorealistic" {
        return Ok(());
    }
    // Keep authored material bindings under neutral studio lighting.
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "materials"
                | "pbr"
                | "glb_materials"
                | "subsurface"
                | "pbr_catalogs"
                | "ray_scale"
                | "context"
        )
    });
    let white = mode == "white";
    let clay = mode == "clay";
    if white || clay {
        art["clay"] = json!(true);
        art["studio_monochrome"] = json!(if white { 0.65 } else { 0.235 });
        art["grove"] = json!(0.);
    }
    let (key, fill, exposure, ground) = match mode {
        "white" => (12., 0.19, 0.78, 0.245),
        "clay" => (14., 0.23, 0.54, 0.355),
        _ => (10., 0.52, 0.68, 0.46),
    };
    art["studio_set"] = json!({"floor_rgb":[ground,ground,ground],"roughness":0.84});
    if mode == "material" && art.get("glb_materials").is_none() {
        art["glb_materials"] = json!(true);
    }
    let (size, side, back) = if white {
        ([36., 38.], 1.35, 4.3)
    } else {
        ([39., 46.], 2.8, 6.)
    };
    art["softboxes"] = json!([
        {"azimuth_deg":-142.,"elevation_deg":42.,"radiance":[key,key,key],"size_deg":size},
        {"azimuth_deg":-28.,"elevation_deg":27.,"radiance":[side,side,side],"size_deg":[21.,37.]},
        {"azimuth_deg":108.,"elevation_deg":38.,"radiance":[back,back,back],"size_deg":[32.,38.]}
    ]);
    for (k, v) in [
        ("fill", fill),
        ("exposure", exposure),
        ("contrast", 1.04),
        ("grain", 0.),
        ("bloom", 0.),
        ("haze", 0.),
    ] {
        art[k] = json!(v);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_modes_keep_authored_art_and_separate_neutral_materials() {
        let original = json!({"direct":8,"pbr":{"Stitch":{"roughness":0.42}},"exposure":0.21,"grain":0.12,"environment":{"file":"sky.hdr"}});
        let mut photo = original.clone();
        apply(&mut photo, "photorealistic").unwrap();
        assert_eq!(photo, original);
        let mut studio = original.clone();
        apply(&mut studio, "material").unwrap();
        assert_eq!(studio["pbr"], original["pbr"]);
        assert!(studio.get("environment").is_none());
        assert_eq!(studio["grain"], 0.);
        assert!(studio["softboxes"].is_array());
        let gray = ["clay", "white"].map(|name| {
            let mut art = original.clone();
            apply(&mut art, name).unwrap();
            assert_eq!(art["clay"], true);
            art["studio_monochrome"].as_f64().unwrap()
        });
        assert!(gray[0] < gray[1]);
    }

    #[test]
    fn display_options_are_static_only() {
        let options = Options::default();
        for name in MODES.into_iter().chain(["all"]) {
            validate(&json!({}), &options, name).unwrap();
            assert!(validate(&json!({"video":{}}), &options, name).is_err());
        }
        assert!(validate(&json!({}), &options, "invalid").is_err());
        let opt = Options::parse("trace", &["--exr".into()]).unwrap();
        assert!(validate(&json!({}), &opt, "wireframe").is_err());
        assert!(validate(&json!({}), &opt, "all").is_err());
    }
}
