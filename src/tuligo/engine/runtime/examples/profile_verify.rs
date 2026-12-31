//! profile_verify EXE LIST.json VERIFY_BATCH BASELINE_BATCH NEW_DIR
//! Check the real allocator event stream, adjacent GPU markers and same-view scaling.
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: &Path, v: &Value) {
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap()
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) * 0.5
}
fn replay(bytes: &Value, live: &mut BTreeMap<u64, (usize, u64)>, reset: bool) -> usize {
    // Re-sum the entire live set independently after each event.
    let totals = |map: &BTreeMap<u64, (usize, u64)>| {
        let mut t = [0u64; 2];
        for &(i, n) in map.values() {
            t[i] += n;
        }
        t
    };
    let start = totals(live);
    let mut peak = start;
    let events = bytes["events"].as_array().unwrap();
    for event in events {
        let key = event[0].as_u64().unwrap();
        if event.as_array().unwrap().len() == 1 {
            live.remove(&key).unwrap();
        } else {
            let entry = (
                event[1].as_u64().unwrap() as usize,
                event[2].as_u64().unwrap(),
            );
            assert!(live.insert(key, entry).is_none());
        }
        let t = totals(live);
        for i in 0..2 {
            peak[i] = peak[i].max(t[i]);
        }
    }
    let end = totals(live);
    assert_eq!(bytes["live"], live.len());
    if reset {
        assert!(live.is_empty());
    }
    for (i, h) in ["nonlocal", "local"].iter().enumerate() {
        assert_eq!(bytes[h]["end"], end[i]);
        if !reset {
            assert_eq!(bytes[h]["start"], start[i]);
            assert_eq!(bytes[h]["peak"], peak[i]);
            let parts = bytes[h]["at_peak"].as_object().unwrap();
            assert_eq!(
                parts.values().map(|v| v.as_u64().unwrap()).sum::<u64>(),
                peak[i]
            );
        }
    }
    events.len()
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let list = Path::new(&a[2]).canonicalize().unwrap();
    let verify = Path::new(&a[3]);
    let baseline = Path::new(&a[4]);
    let root = Path::new(&a[5]);
    fs::create_dir(root).unwrap();
    let mut projects = Vec::<(String, std::path::PathBuf)>::new();
    let mut checks = Vec::new();
    let mut batch_peak = 0;
    for (i, path) in read(&list)["projects"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let source = list
            .parent()
            .unwrap()
            .join(path.as_str().unwrap())
            .canonicalize()
            .unwrap();
        let mut spec = read(&source);
        let dir = verify.join(format!("{i:03}"));
        let n = read(&dir.join("manifest.json"))["frames"].as_u64().unwrap();
        let mut errors = vec![];
        let mut empty = vec![];
        let mut live = BTreeMap::new();
        let mut events = 0;
        let mut submissions = 0u64;
        let mut project_peak = 0;
        for j in 0..n {
            let base = dir.join(format!("frames/{j:06}"));
            assert!(
                fs::read(base.with_extension("png")).unwrap()
                    == fs::read(baseline.join(format!("{i:03}/frames/{j:06}.png"))).unwrap()
            );
            let m = read(&base.with_extension("json"));
            let g = &m["profile"]["gpu"];
            assert_eq!(g["lost"], 0);
            let sum = g["sum_s"].as_f64().unwrap();
            let outer = g["outer_s"].as_f64().unwrap();
            let stages = g["stages_s"].as_object().unwrap();
            let passes = g["ray_passes_s"].as_array().unwrap();
            assert!(
                (sum - stages.values().map(|t| t.as_f64().unwrap()).sum::<f64>()).abs() < 1e-10
            );
            assert!(
                (stages["ray_trace"].as_f64().unwrap()
                    - passes.iter().map(|t| t.as_f64().unwrap()).sum::<f64>())
                .abs()
                    < 1e-10
            );
            assert!(sum <= g["span_s"].as_f64().unwrap() + 1e-9);
            submissions += g["submissions"].as_u64().unwrap();
            errors.push(100. * (outer - sum).abs() / outer);
            for t in g["empty_ticks"].as_array().unwrap() {
                empty.push(t.as_f64().unwrap() * g["period_ns"].as_f64().unwrap());
            }
            let b = &m["profile"]["bytes"];
            events += replay(b, &mut live, false);
            project_peak = project_peak.max(b["local"]["peak"].as_u64().unwrap());
            batch_peak = batch_peak.max(project_peak);
            assert_eq!(b["local"]["project_peak"], project_peak);
            assert_eq!(b["local"]["batch_peak"], batch_peak);
        }
        events += replay(&read(&dir.join("profile-reset.json")), &mut live, true);
        let check = json!({"project":i,"identical":n,"submissions":submissions,"peak_bytes":project_peak,"events":events,
            "max_delta_pct":errors.iter().copied().reduce(f64::max),"median_delta_pct":median(errors.clone()),"delta_pct":errors,"empty_median_ns":median(empty)});
        println!("{check}");
        checks.push(check);
        if projects.iter().any(|(_, s)| s == &source) {
            continue;
        }
        for field in ["art", "glb"] {
            if let Some(rel) = spec[field].as_str() {
                spec[field] = json!(source.parent().unwrap().join(rel).canonicalize().unwrap());
            }
        }
        // Change only spp. Three cyclic orders plus a warmup to reduce clock bias.
        let mut view = spec["views"][0].clone();
        spec["views"] = json!([64, 16, 32, 64, 32, 64, 16, 64, 16, 32].map(|s| {
            view["spp"] = s.into();
            view.clone()
        }));
        let name = format!("model-{i}.json");
        write(&root.join(&name), &spec);
        projects.push((name, source));
    }
    write(&root.join("checks.json"), &json!(checks));
    let list = root.join("scaling.json");
    write(
        &list,
        &json!({"projects":projects.iter().map(|p|&p.0).collect::<Vec<_>>()}),
    );
    let output = root.join("samples");
    let run = Command::new(&a[1])
        .arg("batch")
        .arg(list)
        .arg(&output)
        .args(["--profile", "gpu", "--json"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    for (i, c) in checks.iter_mut().take(projects.len()).enumerate() {
        let mut groups = BTreeMap::<u64, Vec<f64>>::new();
        for j in 1..10 {
            let m = read(&output.join(format!("{i:03}/frames/{j:06}.json")));
            let t = m["profile"]["gpu"]["stages_s"]["ray_trace"]
                .as_f64()
                .unwrap();
            groups
                .entry(m["spp"].as_u64().unwrap())
                .or_default()
                .push(t * 1000.);
        }
        let ms = [16, 32, 64].map(|s| median(groups[&s].clone()));
        c["ray_ms"] = json!(groups);
        c["median_ms"] = json!(ms);
        c["ratio"] = json!(ms.map(|x| x / ms[0]));
        assert!(ms[0] < ms[1] && ms[1] < ms[2]);
        println!("project {i} {ms:?} ms");
    }
    write(&root.join("checks.json"), &json!(checks));
}
