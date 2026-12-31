//! Follow pbr_review with warm camera moves at the same sample count.
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command, time::Instant};
fn read(p: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: impl AsRef<Path>, v: &Value) {
    fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let exe = [1, 2].map(|i| fs::canonicalize(&args[i]).unwrap());
    let repo = std::env::current_dir().unwrap();
    let out = fs::canonicalize(&args[3]).unwrap();
    let mut data = json!({});
    for (i, m) in read(out.join("results.json"))
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let name = m["name"].as_str().unwrap();
        std::env::set_current_dir(out.join(name)).unwrap();
        let source = repo.join(m["source"].as_str().unwrap());
        let old = read("before-1/frames/000000.json");
        let shot = read("shot.json");
        let views = [0., -8., -4., 4., 8., 0.].map(|deg: f64| {
            let mut s = shot.clone();
            let (sn, cs) = deg.to_radians().sin_cos();
            let [x, y, z]: [f64; 3] = serde_json::from_value(s["eye_m"].clone()).unwrap();
            let [a, b, _]: [f64; 3] = serde_json::from_value(s["target_m"].clone()).unwrap();
            s["eye_m"] = json!([
                a + (x - a) * cs - (y - b) * sn,
                b + (x - a) * sn + (y - b) * cs,
                z
            ]);
            json!({"width":old["width"],"height":old["height"],"spp":old["spp"],"shot":s})
        });
        for j in 0..2 {
            let k = (i + j) % 2;
            let tag = ["before", "after"][k];
            let output = format!("{tag}-series");
            let path = format!("{output}.json");
            write(
                &path,
                &json!({"views":views,"art":format!("{tag}-art.json"),"glb":if k==0{json!(source)}else{json!("baked/model.glb")}}),
            );
            let res = Command::new(&exe[k])
                .args(["studio", &path, &output, "--stream-glb", "--json"])
                .output()
                .unwrap();
            assert!(
                res.status.success(),
                "{} {}",
                String::from_utf8_lossy(&res.stderr),
                String::from_utf8_lossy(&res.stdout)
            );
            let mut rows = vec![];
            for n in 1..=5 {
                let f = read(format!("{output}/frames/{n:06}.json"));
                assert!(
                    f["edit"]["resident"] == true
                        && f["retone"] == false
                        && f["reuse"]["traced_pixels"]
                            == old["width"].as_u64().unwrap() * old["height"].as_u64().unwrap()
                        && f["spp"] == old["spp"],
                    "{f}"
                );
                rows.push(json!({"to_png_ms":f["to_png_s"].as_f64().unwrap()*1000.,"trace_ms":f["gpu_pipeline_guides_trace_copy_s"].as_f64().unwrap()*1000.}));
            }
            println!("{name} {tag} {rows:?}");
            data[name][tag] = json!(rows);
            write(out.join("series.json"), &data);
        }
        let mut times = vec![m["bake"]["process_ms"].clone()];
        for _ in 0..2 {
            let dir = std::env::temp_dir().join(format!(
                "tuligo-repeat-{name}-{}-{}",
                std::process::id(),
                times.len()
            ));
            let start = Instant::now();
            let res = Command::new(&exe[1])
                .arg("bake")
                .arg(&source)
                .arg("bake.json")
                .arg(&dir)
                .arg("--json")
                .output()
                .unwrap();
            times.push(json!(start.elapsed().as_secs_f64() * 1000.));
            assert!(res.status.success());
            for file in ["basecolor.png", "mr.png", "normal.png", "model.glb"] {
                assert_eq!(
                    fs::read(dir.join(file)).unwrap()
                        == fs::read(Path::new("baked").join(file)).unwrap(),
                    true,
                    "{file} changed"
                );
            }
            fs::remove_dir_all(&dir).unwrap();
        }
        data[name]["bake_ms"] = json!(times);
        write(out.join("series.json"), &data);
    }
}
