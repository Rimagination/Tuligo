use super::*;

#[test]
fn bundled_project_is_self_contained() {
    let job = run("example", &[]).unwrap();
    let model = geometry::model(&job["model"]).unwrap();
    let report = geometry::inspect(&model, job.get("rules")).unwrap();
    assert_eq!(report["geometry_passed"], true);
    assert_eq!(report["delivery_allowed"], false);
    assert!(geometry::inspect(&model, None).unwrap()["geometry_passed"].is_null());
    let (points, mats) = geometry::proof_mesh(&model).unwrap();
    assert_eq!(
        points.len(),
        36 * report["triangles"].as_u64().unwrap() as usize
    );
    assert_eq!(mats.len(), 3);
    let beats = direction::plan_beats(&job["beats"], None, Some(&job)).unwrap();
    assert_eq!(beats["review_required"], false);
    let poses = direction::render_timeline(&job["video"], [[0.; 3], [1.; 3]], 0.75).unwrap();
    assert_eq!(poses.len(), 48);
    assert_eq!(poses[39]["shot"], poses[47]["shot"]);
    assert_eq!(beats["frames"], poses.len());
}
#[test]
fn reject_inapplicable_or_ambiguous_options() {
    for args in [
        vec!["--mp4"],
        vec!["--unexpected"],
        vec!["--height"],
        vec!["--width", "100", "--width", "200"],
        vec!["-", "-"],
    ] {
        assert!(Options::parse(
            "preview",
            &args.into_iter().map(String::from).collect::<Vec<_>>()
        )
        .is_err());
    }
    assert!(Options::parse("model", &["--oidn-shared".into(), "a.dll".into()]).is_err());
    assert!(parse(b"\xef\xbb\xbf{}").is_ok());
}
