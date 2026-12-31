use super::*;

#[test]
fn profile_modes_are_opt_in_and_scoped() {
    for action in ["batch", "studio", "trace", "animate"] {
        for mode in ["gpu", "memory", "full", "verify"] {
            if cfg!(feature = "no-profiling") {
                assert!(Options::parse(action, &["--profile".into(), mode.into()]).is_err());
                continue;
            }
            assert_eq!(
                Options::parse(action, &["--profile".into(), mode.into()])
                    .unwrap()
                    .value("profile"),
                Some(mode)
            );
        }
        assert!(Options::parse(action, &["--profile".into(), "other".into()]).is_err());
    }
    assert!(Options::parse("diagnose", &["--profile".into(), "gpu".into()]).is_err());
}

#[test]
fn gpu_samples_separate_first_frames_missing_data_and_local_peaks() {
    let mut data = fixture();
    assert!(analyze(&data, None)["profile"].is_null());
    let mut p = json!({"version":1,"gpu":{"stages_s":{"ray_trace":0.025},"submissions":1,
        "sum_s":0.025,"span_s":0.028,"lost":0},
        "bytes":{"local":{"start":0,"peak":100,"end":60,"at_peak":{"texture":100}},
        "nonlocal":{"start":0,"peak":40,"end":0}}});
    p["cpu"] = json!({"stages_s":{"despike":0.005},"workspace_bytes":1234});
    let frames = &mut data.projects[0].frames;
    frames[0].profile = gpu::parse_profile(&p).unwrap();
    p["gpu"]["stages_s"]["ray_trace"] = json!(0.01);
    p["gpu"]["sum_s"] = json!(0.01);
    frames[1].profile = gpu::parse_profile(&p).unwrap();
    frames[2].profile = json!({"version":1,"gpu_unavailable":true});
    p["bytes"]["local"]["peak"] = json!(30);
    assert!(gpu::parse_profile(&p).is_err());
    let result = analyze(&data, None);
    let s = &result["profile"];
    assert_eq!(s["stages"]["ray_trace"]["first"]["p50_s"], 0.025);
    assert_eq!(s["stages"]["ray_trace"]["resident"]["n"], 1);
    assert_eq!(s["sum"]["p50_s"], 0.01);
    assert_eq!(s["cpu_stages"]["despike"]["n"], 1);
    assert_eq!(s["workspace_peak_bytes"], 1234);
    assert!(gpu::parse_profile(&json!({"version":1,"cpu":{"stages_s":{"queue":-1}}})).is_err());
    assert_eq!(s["local_peak_bytes"], 100);
    assert_eq!(s["unavailable"], 1);
    let doc = json!({"current":result});
    assert!(report::markdown(&doc).contains("ray_trace"));
    assert!(report::html(&doc).contains("<polyline"));
}
fn frame(i: usize, t: f64) -> Frame {
    reader::sample(&json!({"to_png_s":t,"width":800,"height":600,"spp":32,"edit":{"resident":i>0},"retone":false}),0,i).unwrap()
}
fn fixture() -> Series {
    let mut a = vec![
        frame(0, 4.),
        frame(1, 0.1),
        frame(2, 0.1),
        frame(3, 0.1),
        frame(4, 0.1),
        frame(5, 0.57),
        frame(6, 1.),
        frame(7, 3.),
    ];
    a[0].hit = Some(false);
    a[0].open = Some(1.2);
    a[1].pipeline = Some(true);
    a[5].stages[1] = Some(0.29);
    a[6].retone = Some(true);
    a[7].raster[0] = 1024;
    let mut b = frame(0, 0.3);
    b.hit = Some(true);
    b.device = Some(true);
    b.open = Some(0.);
    Series {
        projects: vec![
            Project {
                frames: a,
                label: "<script>alert(1)</script>|".into(),
            },
            Project {
                frames: vec![b],
                label: "new".into(),
            },
        ],
        wall: vec![8.],
        rounds: 1,
        run: None,
    }
}
#[test]
fn classifies_frames_and_keeps_wall_time_separate() {
    let d = analyze(&fixture(), None);
    assert_eq!(d["wall"]["p50_s"], 8.);
    assert_eq!(d["resident"]["n"], 6);
    assert_eq!(d["post_only"]["n"], 1);
    assert_eq!(d["first"]["n"], 2);
    assert_eq!(d["open"]["n"], 1);
    assert_eq!(d["device"]["ratio"], 1.);
    assert_eq!(d["program"]["ratio"], 0.5);
    assert_eq!(d["scene_reuses"], 1);
    assert_eq!(d["long_frames"].as_array().unwrap().len(), 1);
    assert_eq!(d["long_frames"][0]["frame"], 5);
    assert_eq!(d["long_frames"][0]["largest_stage"], "denoise_s");
    assert_eq!(d["unscored"], 1);
    assert_eq!(d["slowest"]["frame"], 7);
    assert!(d["cpu"].is_null());
    assert_eq!(
        analyze(&fixture(), Some(0.5))["long_frames"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn percentiles_keep_tails_and_missing_fields() {
    let t = timing((1..=100).map(|x| x as f64));
    assert_eq!(
        t,
        json!({"n":100,"p50_s":50.5,"p95_s":95.,"p99_s":99.,"max_s":100.})
    );
    let s = summarize(&[&frame(0, 1.)]);
    assert!(s["resident"].is_null());
    assert!(s["program"]["ratio"].is_null());
    assert!(reader::sample(&json!({"width":10,"height":10,"spp":8,"to_png_s":-1}), 0, 0).is_err());
}
#[test]
fn refuse_mismatched_workloads_and_escape_output() {
    let mut a = fixture();
    let mut b = fixture();
    assert!(!check_pair(&a, &b).unwrap());
    b.projects[0].frames[1].raster[2] = 16;
    assert!(check_pair(&a, &b).is_err());
    a.projects[0].frames[0].hash = Some("a".repeat(64));
    b.projects[0].frames[0].hash = Some("b".repeat(64));
    assert!(check_pair(&a, &b).unwrap_err().contains("hash"));
    let r = json!({"current":analyze(&a,None),"source":"<img src=x>"});
    let page = report::html(&r);
    assert!(!page.contains("<script>") && !page.contains("<img"));
    assert!(page.contains("<svg") && page.contains("&lt;script&gt;"));
    assert!(report::markdown(&r).contains("&#124;"));
    let changes =
        report::changes(&json!({"current":{"cpu":{"p95_s":1.}},"baseline":{"cpu":{"p95_s":0.}}}));
    assert!(changes["cpu"]["p95_pct"].is_null());
}
