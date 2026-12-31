//! Summarize a completed pbr_phase6 run and export previews from real PNGs.
use serde_json::{json, Value};
use std::{fs, path::Path};
fn stats(data: impl Iterator<Item = f64>) -> Value {
    let mut x = data.collect::<Vec<_>>();
    x.sort_by(f64::total_cmp);
    let n = x.len();
    if n == 0 {
        return Value::Null;
    }
    json!({"n":n,"median":(x[(n-1)/2]+x[n/2])*0.5,
        "p95":x[(n*95).div_ceil(100)-1],"max":x[n-1],"min":x[0],
        "mean":x.iter().sum::<f64>()/n as f64,
        "over_250ms":x.iter().filter(|&&v|v>250.).count()})
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let out = Path::new(&args[1]);
    let raw: Value = serde_json::from_slice(&fs::read(out.join("results.json")).unwrap()).unwrap();
    let mut summary = json!({});
    for (n, (x, y, w, h)) in [
        ("bird", (365, 123, 305, 277)),
        ("frog", (252, 203, 300, 354)),
        ("hall", (224, 214, 410, 310)),
    ] {
        let m = &raw[n];
        let delta = m["max_delta"].as_object().unwrap();
        assert_eq!(delta.len(), 4);
        summary[n]["max_delta"] = json!(delta.values().map(|x| x.as_u64().unwrap()).max());
        for tag in ["v5", "v6"] {
            let v = &m[tag];
            let series = v["series"].as_array().unwrap();
            let cold = v["cold"].as_array().unwrap();
            let frames = series
                .iter()
                .flat_map(|r| r["frames"].as_array().unwrap().iter().skip(1))
                .collect::<Vec<_>>();
            assert_eq!(frames.len(), 40);
            let mut report = json!({});
            for field in [
                "to_png_s",
                "gpu_pipeline_guides_trace_copy_s",
                "film_and_png_s",
                "denoise_s",
                "tone_resize_s",
                "png_encode_s",
                "png_write_s",
            ] {
                report[field] = stats(
                    frames
                        .iter()
                        .filter_map(|f| f[field].as_f64().map(|s| s * 1000.)),
                );
            }
            report["device"] = stats(
                series
                    .iter()
                    .map(|s| s["frames"][0]["edit"]["device_open_s"].as_f64().unwrap() * 1000.),
            );
            report["first"] = stats(
                series
                    .iter()
                    .map(|s| s["frames"][0]["to_png_s"].as_f64().unwrap() * 1000.),
            );
            report["cold"] = stats(cold.iter().map(|r| r["wall_ms"].as_f64().unwrap()));
            report["round_ms"] = json!(series
                .iter()
                .map(|s| stats(
                    s["frames"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .skip(1)
                        .map(|x| x["to_png_s"].as_f64().unwrap() * 1000.)
                )["median"]
                    .clone())
                .collect::<Vec<_>>());
            for (field, set) in [("bake", &v["bake"]), ("4k", &m["4k"][tag])] {
                let list = set.as_array().unwrap();
                assert_eq!(list.len(), 3);
                report[field] = stats(list.iter().map(|r| r["wall_ms"].as_f64().unwrap()));
                report[field]["bytes"] = list[0]["bytes"].clone();
                report[field]["encoding_and_pack_ms"] = stats(list.iter().map(|r| {
                    let t = &r["timing"];
                    1000.
                        * (t["pack_write_s"].as_f64().unwrap() + t["png_s"].as_f64().unwrap_or(0.))
                }))["median"]
                    .clone();
            }
            summary[n][tag] = report;
            let dir = out.join(n);
            let img = image::open(dir.join(format!("{tag}-run-0/frames/000000.png"))).unwrap();
            img.thumbnail(480, 400)
                .to_rgb8()
                .save(dir.join(format!("{tag}.png")))
                .unwrap();
            img.crop_imm(x, y, w, h)
                .to_rgb8()
                .save(dir.join(format!("{tag}-detail.png")))
                .unwrap();
        }
    }
    fs::write(
        out.join("summary-ms.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
}
