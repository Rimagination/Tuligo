use super::*;

fn sheet(z: f32) -> Tri {
    Tri {
        p: [Vec3::ZERO, Vec3::X, Vec3::Y].map(|v| v + z * Vec3::Z),
        n: [Vec3::Z; 3],
        uv: None,
        mat: 0,
        group: 0,
    }
}

#[test]
fn reference_respects_camera_axes_occlusion_and_linear_mask() {
    let tris = [sheet(0.), sheet(1.)];
    let views = views::build(&tris, 64).unwrap();
    assert_eq!(views.len(), 6);
    for v in &views {
        assert_eq!(v.down.cross(v.right), v.dir);
        assert_eq!(v.project(Vec3::splat(0.5)), Vec2::splat(0.5));
    }
    let dir = std::env::temp_dir().join(format!(
        "tuligo-bake-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    image::RgbImage::from_pixel(2, 2, image::Rgb([255, 0, 0]))
        .save(dir.join("red.png"))
        .unwrap();
    image::GrayImage::from_pixel(2, 2, image::Luma([128]))
        .save(dir.join("mask.png"))
        .unwrap();
    let data = geometry::pack(
        &json!({"asset":{"version":"2.0"},"buffers":[{"byteLength":4}]}),
        &[0; 4],
    )
    .unwrap();
    let mats = [Material {
        name: "A".into(),
        color: Vec3::ZERO,
        rough: 1.,
        metal: 0.,
        selected: true,
    }];
    let cfg = json!({"views":{"top":{"basecolor":"red.png","metallic":1.,"roughness":0.,"mask":"mask.png"},"bottom":{"basecolor":"red.png"}}});
    let p = paint::Paint::load(&data, &mats, &dir, &cfg, &tris).unwrap();
    fs::remove_dir_all(dir).unwrap();
    let sample = |i: usize| {
        p.shade(
            i,
            &tris[i],
            &mats[0],
            Vec3::splat(1. / 3.),
            [Vec2::ZERO, Vec2::X, Vec2::Y],
            &views,
        )
    };
    let front = sample(1);
    assert!(front.edited);
    assert_eq!(front.dirs, 1 << 4);
    assert_eq!(front.color, [188, 0, 0]);
    assert_eq!(front.mr, [255, 127, 128]);
    let rear = sample(0);
    assert!(!rear.edited);
    assert_eq!(rear.color, [0; 3]);
    assert_eq!(rear.mr, [255, 255, 0]);
    assert_eq!(rear.normal, [128, 128, 255]);
}

#[test]
fn shared_uv_edge_is_legal_but_double_coverage_is_not() {
    let a = [Vec2::ZERO, Vec2::X, Vec2::Y];
    let b = [Vec2::ONE, Vec2::X, Vec2::Y];
    assert!(cover(&[a, a], 16).is_err());
    let (hits, missed) = cover(&[a, b], 16).unwrap();
    assert_eq!(missed, 0);
    assert!(hits.iter().all(|h| h.face != EMPTY));
}

#[test]
fn padding_expands_one_ring_at_a_time_without_row_wrap() {
    let mut hits = vec![
        Hit {
            face: EMPTY,
            xy: Vec2::ZERO
        };
        25
    ];
    let mut img = vec![Pixel::default(); 25];
    hits[10].face = 0;
    img[10].mr = [255, 53, 94];
    bleed(&mut img, &mut hits, 5, 1);
    for i in 0..25 {
        let filled = [5, 10, 11, 15].contains(&i);
        assert_eq!(hits[i].face != EMPTY, filled);
        assert_eq!(img[i].mr == img[10].mr, filled);
    }
}
#[test]
fn both_png_profiles_round_trip_identical_pixels() {
    let pixels = (0..1024)
        .map(|i| Pixel {
            color: [i as u8, (i / 32) as u8, (i * 37) as u8],
            ..Pixel::default()
        })
        .collect::<Vec<_>>();
    for compact in [true, false] {
        let bytes = png(&pixels, 32, compact, |p| p.color).unwrap();
        let img = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert!(img.pixels().zip(&pixels).all(|(a, b)| a.0 == b.color));
    }
}
