//! film_report EXE C2_DIR. Reads the three-model archive from profile_bench control.
//! All durations in the receipt are seconds. Include every recorded resident sample.
use serde_json::{json, Value};
use std::{fmt::Write as _, fs, path::Path, process::Command};
#[path = "../src/native/stats.rs"]
mod stats;
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn pct(x: f64, y: f64) -> f64 {
    100. * (x / y - 1.)
}
fn dist(samples: impl Iterator<Item = f64>) -> Value {
    let mut x = samples.enumerate().collect::<Vec<_>>();
    let s = stats::distribution(&mut x).unwrap();
    json!({"n":x.len(),"p50":s.median,"p95":s.p95,"p99":s.p99,"max":s.max,"worst":s.slowest})
}
// OS sampler timestamps are UTC Unix milliseconds. Include/exclude an entire
// round across all five modes, without inspecting frame or batch durations.
fn quiet_rounds(dir: &Path, samples: &Path) -> Vec<u64> {
    let mut windows = std::collections::BTreeMap::<u64, (u64, u64)>::new();
    for frame in read(&dir.join("frames.json")).as_array().unwrap() {
        let ms = frame["metrics"]["start_ms"].as_u64().unwrap();
        let window = windows
            .entry(frame["round"].as_u64().unwrap())
            .or_insert((ms, ms));
        window.0 = window.0.min(ms);
        window.1 = window.1.max(ms);
    }
    let log = fs::read_to_string(samples).unwrap();
    let active: Vec<u64> = log
        .lines()
        .filter_map(|line| {
            let (time, n) = line.split_once(',')?;
            (n != "0").then(|| time.parse().unwrap())
        })
        .collect();
    windows
        .into_iter()
        .filter_map(|(round, (start, end))| {
            (!active
                .iter()
                .any(|&ms| ms + 5000 >= start && ms <= end + 5000))
            .then_some(round)
        })
        .collect()
}
fn analyze(dir: &Path, run: &str, rounds: Option<&[u64]>) -> Value {
    let included = |v: &Value| rounds.is_none_or(|r| r.contains(&v["round"].as_u64().unwrap()));
    let raw = read(&dir.join("frames.json"));
    let rows = raw
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["run"] == run && included(f))
        .collect::<Vec<_>>();
    assert!(!rows.is_empty());
    let summary = read(&dir.join("summary.json"));
    let runs = summary
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["run"] == run && included(s));
    let wall = dist(runs.clone().map(|s| {
        assert_eq!(s["frames"], s["identical"]);
        num(&s["wall_s"])
    }));
    let mut out = json!({"wall":wall,"frames":rows.len()});
    let mut grouped = Vec::new();
    for i in 0..=4 {
        let project = rows.iter().copied().filter(|f| i == 4 || f["project"] == i);
        let resident = project.clone().filter(|f| {
            f["frame"] != 0
                && f["metrics"]["edit"]["resident"] == true
                && f["metrics"]["retone"] == false
        });
        let mut stats = json!({});
        for field in [
            "to_png_s",
            "denoise_s",
            "tone_resize_s",
            "gpu_pipeline_guides_trace_copy_s",
            "film_and_png_s",
            "png_encode_s",
            "png_write_s",
        ] {
            stats[field] = dist(resident.clone().map(|f| num(&f["metrics"][field]) * 1000.));
        }
        stats["over_200_ms"] = json!(resident
            .clone()
            .filter(|f| num(&f["metrics"]["to_png_s"]) > 0.2)
            .count());
        stats["first"] = dist(
            project
                .filter(|f| f["frame"] == 0)
                .map(|f| num(&f["metrics"]["to_png_s"]) * 1000.),
        );
        stats["first_resident"] = dist(
            resident
                .clone()
                .filter(|f| f["frame"] == 1)
                .map(|f| num(&f["metrics"]["to_png_s"]) * 1000.),
        );
        stats["worst"] = resident
            .clone()
            .nth(stats["to_png_s"]["worst"].as_u64().unwrap() as usize)
            .unwrap()
            .clone();
        grouped.push(stats);
    }
    out["all"] = grouped.pop().unwrap();
    out["projects"] = Value::Array(grouped);
    out
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let root = Path::new(&a[2]);
    let main = root.join("runs");
    let mut data = json!({});
    for scenario in ["runs", "overlap", "load", "threads"] {
        let dir = root.join(scenario);
        if !dir.join("summary.json").exists() {
            continue;
        }
        let names = if scenario == "threads" {
            ["4", "6", "8", "12", "16"]
        } else {
            ["before", "before-full", "off", "full", "stripped"]
        };
        for name in names {
            let row = analyze(&dir, name, None);
            let t = &row["all"]["to_png_s"];
            println!(
                "{scenario} {name} wall {:.3} p50 {:.2} p95 {:.2} max {:.2}",
                num(&row["wall"]["p50"]),
                num(&t["p50"]),
                num(&t["p95"]),
                num(&t["max"])
            );
            data[scenario][name] = row;
        }
    }
    let samples = root.join("compiler.csv");
    if samples.exists() {
        let rounds = quiet_rounds(&main, &samples);
        if !rounds.is_empty() {
            for name in ["before", "before-full", "off", "full", "stripped"] {
                data["quiet"][name] = analyze(&main, name, Some(&rounds));
            }
            data["quiet_rounds"] = json!(rounds);
        }
    }
    let m = &data["runs"];
    let names = [
        ("before", "B2 关闭"),
        ("off", "C2 关闭"),
        ("before-full", "B2 完整"),
        ("full", "C2 完整"),
        ("stripped", "C2 编译剔除"),
    ];
    let projects = ["金属翠鸟", "黄色树蛙", "大理石柱廊", "翠鸟回切"];
    let mut report = String::from(
        r##"<!DOCTYPE html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline';img-src 'self' file:">
<title>Tuligo C2 · 三模型对照</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#f2f5f2;color:#163b39;font:15px/1.65 "Segoe UI","Microsoft YaHei",sans-serif;font-variant-numeric:tabular-nums}
main{width:min(94%,1152px);margin:28px auto 68px}header{padding:31px 4%;border-radius:14px;background:#103733;color:#eff6ed;border-top:6px solid #7ee1b7}header b{font-size:12px;letter-spacing:.21em;color:#8ee3c2}
h1{font-size:clamp(22px,4vw,36px);margin:6px 0}h2{margin:34px 0 8px;font-size:21px}p{margin:8px 0}a{color:#006958}
div{overflow:auto;border-radius:10px}table{border-collapse:collapse;width:100%;white-space:nowrap;background:white;font-size:14px}th,td{border-bottom:1px solid #dce5df;text-align:right;padding:11px 13px}th{background:#dcece4}th:first-child,td:first-child{text-align:left}tr:hover{background:#f0faf5}
section{display:grid;grid-template-columns:1fr 1fr;gap:12px}figure{margin:0;text-align:center}img{max-width:100%;max-height:415px;border-radius:9px}figcaption{color:#43645d;font-size:14px}
.bar{display:inline-block;height:8px;border-radius:8px;background:#10826f;margin:0 10px}small{color:#5b7169}summary{cursor:pointer;font-weight:600;margin:16px 0 8px}
</style><main><header><b>TULIGO　/　WATERFRAME　+　RUST</b><h1>C2 · CPU 后处理与帧时间对照</h1>"##,
    );
    let h = &mut report;
    writeln!(h,"<p>RTX 4070 Laptop GPU · 64 spp · 每组 {} 轮 × 44 帧 · 五组共 {} 张 PNG 逐帧匹配</p></header>",m["off"]["wall"]["n"],m["off"]["frames"].as_u64().unwrap()*5).unwrap();
    h.push_str(r#"<p><a href="diagnostics.html">CPU 与 GPU 细分</a>　<a href="summary.json">统计数据</a>　<a href="runs/frames.json">逐帧收据</a>　<a href="host-load.csv">编译负载记录</a></p>
<h2>01　同步渲染</h2><p>批次耗时为启动到退出的中位数。常驻样本排除每个项目的首帧和仅调色帧，包含所有异常值。降噪和显色列取常驻中位数。</p>"#);
    let rows = |h: &mut String, s: &Value| {
        h.push_str("<div><table><tr><th>配置</th><th>整批 秒</th><th>首帧 ms</th><th>常驻 P50</th><th>P95</th><th>P99</th><th>最长 ms</th><th>降噪 ms</th><th>显色 ms</th><th>超过 200 ms</th></tr>");
        for (key, name) in names {
            let row = &s[key];
            let a = &row["all"];
            let t = &a["to_png_s"];
            writeln!(h,"<tr><td>{name}</td><td>{:.3}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{}</td></tr>",num(&row["wall"]["p50"]),num(&a["first"]["p50"]),num(&t["p50"]),num(&t["p95"]),num(&t["p99"]),num(&t["max"]),num(&a["denoise_s"]["p50"]),num(&a["tone_resize_s"]["p50"]),a["over_200_ms"]).unwrap();
        }
        h.push_str("</table></div>");
    };
    rows(h, m);
    if data["quiet"].is_object() {
        write!(h,"<details open><summary>同轮复核 · 未采到编译活动的轮次 {}</summary><p>按每轮首末帧起始时间向两侧各扩展 5 秒。若其中任一次系统采样检测到 rustc，复核表排除这整轮的全部五组。上表保留所有样本。未观测到编译不代表没有其他负载。</p>",data["quiet_rounds"]).unwrap();
        rows(h, &data["quiet"]);
        h.push_str("</details>");
    }
    h.push_str("<h2>02　采集成本与版本差异</h2><div><table><tr><th>比较方向</th><th>整批中位数</th><th>常驻 P50</th><th>常驻 P95</th><th>常驻 P99</th></tr>");
    for (x, y, label) in [
        ("off", "before", "B2 关闭 → C2 关闭"),
        ("full", "before-full", "B2 完整 → C2 完整"),
        ("full", "off", "C2 关闭 → 完整"),
        ("off", "stripped", "C2 编译剔除 → 运行时关闭"),
    ] {
        write!(
            h,
            "<tr><td>{label}</td><td>{:+.2}%</td>",
            pct(num(&m[x]["wall"]["p50"]), num(&m[y]["wall"]["p50"]))
        )
        .unwrap();
        for q in ["p50", "p95", "p99"] {
            write!(
                h,
                "<td>{:+.2}%</td>",
                pct(
                    num(&m[x]["all"]["to_png_s"][q]),
                    num(&m[y]["all"]["to_png_s"][q])
                )
            )
            .unwrap();
        }
        h.push_str("</tr>");
    }
    h.push_str("</table></div><p>负值代表耗时缩短。剔除组和运行时关闭组使用同一份 C2 源码。差异还受后台编译、频率和写盘影响，不能把负开销理解为采集提速。</p><h2>03　逐项目常驻时间 · 毫秒</h2>");
    for (base, new, label) in [
        ("before", "off", "关闭采集"),
        ("before-full", "full", "完整采集"),
    ] {
        write!(h,"<h3>{label}</h3><div><table><tr><th>项目</th><th>B2 P50</th><th>C2 P50</th><th>变化</th><th>B2 P95</th><th>C2 P95</th><th>B2 最长</th><th>C2 最长</th><th>降噪 B2 → C2</th><th>显色 B2 → C2</th></tr>").unwrap();
        for (i, name) in projects.iter().enumerate() {
            let b = &m[base]["projects"][i];
            let c = &m[new]["projects"][i];
            let (bt, ct) = (&b["to_png_s"], &c["to_png_s"]);
            write!(h,"<tr><td>{name}</td><td>{:.2}</td><td>{:.2}</td><td>{:+.2}%</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td>",num(&bt["p50"]),num(&ct["p50"]),pct(num(&ct["p50"]),num(&bt["p50"])),num(&bt["p95"]),num(&ct["p95"]),num(&bt["max"]),num(&ct["max"])).unwrap();
            for key in ["denoise_s", "tone_resize_s"] {
                write!(
                    h,
                    "<td>{:.2} → {:.2}</td>",
                    num(&b[key]["p50"]),
                    num(&c[key]["p50"])
                )
                .unwrap();
            }
            h.push_str("</tr>");
        }
        h.push_str("</table></div>");
    }
    for (key, label) in [("overlap", "异步后处理"), ("load", "两个并发 CPU 计算线程")]
    {
        if data[key].is_object() {
            write!(h, "<details><summary>补充试验 · {label}</summary>").unwrap();
            rows(h, &data[key]);
            h.push_str("</details>");
        }
    }
    if data["threads"].is_object() {
        h.push_str("<details><summary>优化期间的线程筛选 · 两轮预试</summary><p>各档以相同的四个项目顺序运行。下图为常驻帧 P50，条形长度按毫秒计。</p>");
        for n in ["4", "6", "8", "12", "16"] {
            let v = &data["threads"][n]["all"]["to_png_s"];
            let p = num(&v["p50"]);
            write!(h,"<p>{n} 线程 <span class=\"bar\" style=\"width:{:.2}%\"></span> {p:.2} ms · P95 {:.2} ms</p>",p*0.25,num(&v["p95"])).unwrap();
        }
        h.push_str("</details>");
    }
    h.push_str("<h2>04　相同镜头与细节</h2><p>左侧为 B2 关闭，右侧为 C2 完整采集。点击图片查看原始 PNG。局部截取保持原始像素。</p>");
    for (i, (x, y)) in [(446, 175), (260, 195), (340, 85)].iter().enumerate() {
        let mut images = Vec::new();
        for group in ["before", "full"] {
            let path = format!("runs/{group}-0/{i:03}/frames/000000.png");
            let img = image::open(root.join(&path)).unwrap().into_rgb16();
            let crop = format!("detail-{i}-{group}.png");
            image::imageops::crop_imm(&img, *x, *y, 192, 144)
                .to_image()
                .save(root.join(&crop))
                .unwrap();
            images.push((img, path, crop));
        }
        let (width, height) = images[0].0.dimensions();
        assert!(images[0].0 == images[1].0);
        write!(
            h,
            "<h3>{}　<small>{width} × {height} · RGB16 · 相异像素 0</small></h3>",
            projects[i]
        )
        .unwrap();
        for detail in [false, true] {
            h.push_str("<section>");
            for ((_, full, crop), label) in images.iter().zip(["B2", "C2"]) {
                let path = if detail { crop } else { full };
                let scale = if detail { "width=384" } else { "" };
                write!(h,r#"<figure><a href="{path}"><img {scale} src="{path}" alt="{label} {i}"></a><figcaption>{label}</figcaption></figure>"#).unwrap();
            }
            h.push_str("</section>");
        }
    }
    h.push_str("</main></html>");
    let cmd = Command::new(&a[1])
        .arg("diagnose")
        .arg(&main)
        .args(["--run", "full", "--baseline"])
        .arg(&main)
        .args(["--baseline-run", "before-full", "--format", "html"])
        .output()
        .unwrap();
    assert!(cmd.status.success(), "{cmd:?}");
    fs::write(root.join("diagnostics.html"), cmd.stdout).unwrap();
    fs::write(root.join("comparison.html"), report).unwrap();
    fs::write(
        root.join("summary.json"),
        serde_json::to_vec_pretty(&data).unwrap(),
    )
    .unwrap();
}
