use super::*;

#[test]
fn only_real_folds_collect_wear_and_soil() {
    // Two faces sharing the X axis and a coplanar diagonal off that axis.
    let face = |p: [Vec3; 3]| {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        Tri {
            p,
            n: [n; 3],
            mat: 0,
            group: 0,
            uv: None,
        }
    };
    let flat = face([Vec3::ZERO, Vec3::X, Vec3::Y]);
    let other = face([Vec3::X, Vec3::X + Vec3::Y, Vec3::Y]);
    let pair = [flat, other];
    assert_eq!(creases::Creases::new(&pair, |_| true).count, 0);
    for (side, mask) in [(Vec3::Z, Vec2::Y), (-Vec3::Z, Vec2::X)] {
        let wall = face([Vec3::X, Vec3::ZERO, side]);
        let tris = [flat, other, wall];
        let edges = creases::Creases::new(&tris, |_| true);
        assert_eq!(edges.count, 1);
        assert_eq!(edges.sample(0, Vec3::X * 0.75, 0.1), mask);
        assert!((edges.sample(0, Vec3::new(0.75, 0.05, 0.), 0.1) - 0.5 * mask).length() < 1e-5);
        assert_eq!(edges.sample(0, Vec3::new(0.75, 0.11, 0.), 0.1), Vec2::ZERO);
        assert_eq!(edges.sample(9, Vec3::X * 0.75, 0.1), Vec2::ZERO);
        assert_eq!(creases::Creases::new(&tris, |_| false).count, 0);
    }
    let layer = Finish::parse(
        &material("Wood"),
        &json!({"wear":0.8,"grime":0.7,"dust":0.6}),
        0.,
    )
    .unwrap();
    let eval = |mask, open| layer.shade(Vec3::ZERO, Vec3::Z, mask, open);
    let clean = eval(Vec2::ZERO, false);
    assert!(eval(Vec2::X, false).rough < clean.rough);
    assert!(eval(Vec2::Y, false).base.x < clean.base.x);
    assert!(eval(Vec2::ZERO, true).rough > clean.rough);
}

#[test]
fn sample_change_invalidates_one_slot_without_repacking_uvs() {
    let dir = std::env::temp_dir().join(format!(
        "tuligo-detail-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mats = [material("A"), material("B")];
    let cfg =
        json!({"cache":true,"finish":{"A":{"detail":{"basecolor":"tile.png","tile_m":0.25}}}});
    let sample = |color| {
        image::RgbImage::from_pixel(4, 4, image::Rgb([color, 128u8, 50u8]))
            .save(dir.join("tile.png"))
            .unwrap();
        Set::load(
            &cfg,
            &mats,
            &[],
            &dir,
            &mut paint::Library::default(),
            |_| false,
        )
        .unwrap()
    };
    let first = sample(50);
    let start = cache::Cache::open(&cfg, None, b"test", &mats, 1, 1, &first.report)
        .unwrap()
        .unwrap();
    start
        .store(
            &dir,
            &[Pixel::default()],
            &mats,
            &[[Vec2::ZERO, Vec2::X, Vec2::Y]],
            &json!({}),
        )
        .unwrap();
    let second = sample(125);
    let again = cache::Cache::open(&cfg, Some(&dir), b"test", &mats, 1, 1, &second.report)
        .unwrap()
        .unwrap();
    assert!(again.layout.is_some());
    assert!(again.sample(0, 0).is_none());
    assert!(again.sample(0, 1).is_some());
    fs::remove_dir_all(dir).unwrap();
}

fn material(name: &str) -> Material {
    Material {
        name: name.into(),
        color: Vec3::splat(0.25),
        rough: 0.45,
        metal: 0.,
        selected: true,
    }
}
#[test]
fn material_rules_and_world_fields() {
    for (name, kind) in [
        ("Walnut", "wood"),
        ("陶釉", "glaze"),
        ("Brass", "metal"),
        ("Stone", "stone"),
        ("Linen", "fabric"),
        ("Unknown", "matte"),
    ] {
        let m = material(name);
        let layer = Finish::parse(&m, &json!({"dust":0.5,"foot_m":0.05}), 0.).unwrap();
        assert_eq!(layer.kind(), kind);
        let p = Vec3::new(0.11, -0.2, 0.8);
        let a = layer.shade(p, Vec3::Y, Vec2::ZERO, true);
        let b = layer.shade(p, Vec3::Z, Vec2::ZERO, true);
        assert_eq!(a.base, layer.shade(p, Vec3::Y, Vec2::ZERO, true).base);
        assert!(a.slope.is_finite() && b.rough > a.rough);
        assert_ne!(a.base, b.base);
    }
    let m = material("wood");
    let layer = Finish::parse(&m, &json!({"foot_m":0.1,"variation":0.,"relief":0.}), 0.).unwrap();
    let base = layer.shade(Vec3::ZERO, Vec3::X, Vec2::ZERO, true);
    let high = layer.shade(Vec3::Z, Vec3::X, Vec2::ZERO, true);
    assert!(base.base.x < high.base.x && base.rough > high.rough);
    assert_eq!(high.slope, Vec3::ZERO);
    for cfg in [
        json!({"kind":"fake"}),
        json!({"dust":2}),
        json!({"scale_m":0}),
        json!({"region":[0,0,3,2]}),
    ] {
        assert!(Finish::parse(&m, &cfg, 0.).is_err());
    }
}

#[test]
fn swatch_fit_is_masked_bounded_and_improves_quantile_error() {
    let mut reference = image::RgbaImage::from_pixel(12, 8, image::Rgba([255, 0, 0, 0]));
    let mut src = fit::Histogram::new();
    for i in 0..32u8 {
        reference.put_pixel(
            (i % 8) as u32,
            (i / 8) as u32,
            image::Rgba([80 + i, 110 + i, 180 + i, 255]),
        );
        src.add([15 + i, 32 + i, 60 + i]);
    }
    let target = fit::Histogram::reference(&reference, Some(&json!([0, 0, 10, 5]))).unwrap();
    let (lut, report) = src.fit(&target).unwrap();
    assert_eq!(report["reference_pixels"], 32);
    assert_eq!(report["quantile_rmse_after"], 0.);
    assert!(report["quantile_rmse_before"].as_f64().unwrap() > 10.);
    assert_eq!(lut[0][16], 81);
    assert!(fit::Histogram::reference(&reference, Some(&json!([1, 0, 12, 5]))).is_err());
    assert!(fit::Histogram::reference(&reference, Some(&json!([8, 0, 4, 8]))).is_err());
}

#[test]
fn cache_follows_material_changes_and_rejects_corruption() {
    let dir = std::env::temp_dir().join(format!(
        "tuligo-bake-cache-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mats = [material("A"), material("B")];
    let uv = [[Vec2::ZERO, Vec2::X, Vec2::Y]];
    let mut cfg = json!({"cache":true,"finish":"auto"});
    let start = cache::Cache::open(&cfg, None, b"model", &mats, 1, 1, &Value::Null)
        .unwrap()
        .unwrap();
    let pixel = Pixel {
        color: [2, 7, 9],
        ..Pixel::default()
    };
    start.store(&dir, &[pixel], &mats, &uv, &json!({})).unwrap();
    cfg["finish"] = json!({"A":{"swatch":"new.png"},"B":{"seed":1}});
    let load = |data: &[u8]| {
        cache::Cache::open(&cfg, Some(&dir), data, &mats, 1, 1, &Value::Null)
            .unwrap()
            .unwrap()
    };
    let cache = load(b"model");
    assert_eq!(cache.layout.as_ref().unwrap().0, uv);
    assert_eq!(cache.sample(0, 0).unwrap().color, pixel.color);
    assert!(cache.sample(0, 1).is_none());
    assert!(load(b"changed").layout.is_none());
    fs::write(dir.join("surface.bin"), [0; 35]).unwrap();
    assert!(load(b"model").layout.is_none());
    fs::remove_dir_all(dir).unwrap();
}
