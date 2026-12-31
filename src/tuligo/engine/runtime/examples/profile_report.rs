//! profile_report EXE RESULT_DIR
//! Make a local comparison page from the phase-7 workload (runs/ and validation/).
use serde_json::Value;
use std::{fmt::Write as _, fs, path::Path, process::Command};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn ms(v: &Value) -> f64 {
    number(v) * 1000.
}
fn pct(a: &Value, b: &Value) -> f64 {
    100. * (number(a) / number(b) - 1.)
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let root = Path::new(&args[2]);
    let runs = root.join("runs");
    let checks = read(&root.join("validation/checks.json"));
    let mut data = Vec::new();
    for mode in ["before", "off", "gpu", "memory", "full"] {
        let path = root.join(format!("{mode}.json"));
        let result = Command::new(&args[1])
            .arg("diagnose")
            .arg(&runs)
            .args(["--run", mode, "--baseline"])
            .arg(&runs)
            .args([
                "--baseline-run",
                if mode == "off" { "before" } else { "off" },
                "--format",
                "json",
                "--out",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let mut r = read(&path);
        assert_eq!(r["matching_recorded_hashes"], true);
        data.push(r["current"].take());
    }
    let full = &data[4];
    let off = &data[1];
    let mut html = String::from(
        r##"<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none';style-src 'unsafe-inline';img-src 'self' file:">
<title>Tuligo B2 · 渲染与采集对照</title>
<style>
*{box-sizing:border-box}body{margin:auto;background:#f4f6f4;color:#113634;font:15px/1.7 "Segoe UI","Microsoft YaHei",sans-serif;font-variant-numeric:tabular-nums}
main{width:min(1120px,94%);margin:auto;padding:30px 0 65px}header{background:#103b38;color:#fff;border-top:6px solid #86e7c8;border-radius:12px;padding:26px 4%}
header b{color:#8be8cf;letter-spacing:.16em;font-size:12px}h1{font-size:clamp(22px,4vw,36px);margin:8px 0}
h2{margin:36px 0 10px;font-size:21px}h3{margin-bottom:4px}a{color:#006b5b}p{margin:7px 0}
div{overflow:auto;border-radius:10px}table{width:100%;background:#fff;border-collapse:collapse;white-space:nowrap}
td,th{padding:10px 13px;text-align:right;border-bottom:1px solid #dbe3df}th{background:#dfebe6}td:first-child,th:first-child{text-align:left}
tr:last-child{font-weight:600;color:#005e51}section{display:grid;grid-template-columns:1fr 1fr;gap:10px}
img{display:block;max-width:100%;margin:auto;max-height:460px;border-radius:10px}figure{margin:0;text-align:center}figcaption{padding:8px;color:#456561}
</style><main><header><b>TULIGO &nbsp; / &nbsp; WATERFRAME &nbsp; + &nbsp; VULKAN</b>
<h1>B2 · 渲染效果与采集开销</h1>"##,
    );
    writeln!(
        html,
        "<p>五组各 {} 轮 · 每轮 44 帧 · 64 spp · {} 张 PNG 对应哈希一致</p></header>",
        full["rounds"],
        full["frames"].as_u64().unwrap() * 5
    )
    .unwrap();
    html.push_str(r#"<p><a href="overhead.html">查看完整 GPU 诊断</a>　<a href="runs/summary.json">批次原始数据</a>　<a href="validation/checks.json">校验数据</a></p>
<h2>01　运行开销</h2>
<p>按轮次交错运行。变化列以新版关闭采集为基准，正值表示耗时增加。整批取进程墙钟，常驻帧剔除项目首帧及仅调色帧，保留长帧。</p>
<div><table><tr><th>模式</th><th>整批 P50 秒</th><th>首帧 ms</th><th>常驻 P50 ms</th><th>变化</th><th>P95 ms</th><th>变化</th><th>P99 ms</th><th>最长 ms</th></tr>"#);
    for (d, name) in data
        .iter()
        .zip(["修改前", "新版关闭", "仅时间戳", "仅显存", "完整采集"])
    {
        let w = &d["resident"];
        let change = |k: &str| pct(&w[k], &off["resident"][k]);
        let values=format!("<td>{:.3}</td><td>{:.2}</td><td>{:.2}</td><td>{:+.2}%</td><td>{:.2}</td><td>{:+.2}%</td><td>{:.2}</td><td>{:.2}</td>",
            number(&d["wall"]["p50_s"]),ms(&d["first"]["p50_s"]),ms(&w["p50_s"]),change("p50_s"),ms(&w["p95_s"]),change("p95_s"),ms(&w["p99_s"]),ms(&w["max_s"]));
        println!("{name} {values}");
        writeln!(html, "<tr><td>{name}</td>{values}</tr>").unwrap();
    }
    writeln!(html,"</table></div><p>关闭采集相对修改前，常驻 P50 变化 {:+.2}%。完整采集相对关闭，整批中位数变化 {:+.2}%。小幅差异包含时钟频率、调度和写盘波动。</p>",
        pct(&off["resident"]["p50_s"],&data[0]["resident"]["p50_s"]),pct(&full["wall"]["p50_s"],&off["wall"]["p50_s"])).unwrap();
    html.push_str("<h2>02　模型与项目切换</h2><p>帧耗时和主光追均取常驻中位数。显存列为本地堆的引擎分配峰值，驱动列为每帧采样的最大估计值。</p><div><table><tr><th>项目</th><th>修改前 ms</th><th>关闭 ms</th><th>完整 ms</th><th>完整相对关闭</th><th>主光追 ms</th><th>显存 MiB</th><th>驱动 MiB</th></tr>");
    let names = ["金属翠鸟", "黄色树蛙", "大理石柱廊", "翠鸟回切"];
    for (i, name) in names.iter().enumerate() {
        let p = &full["projects"][i]["profile"];
        let t = |j: usize| &data[j]["projects"][i]["resident"]["p50_s"];
        let row=format!("<tr><td>{name}</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td><td>{:+.2}%</td><td>{:.2}</td><td>{:.2}</td><td>{:.2}</td></tr>",
            ms(t(0)),ms(t(1)),ms(t(4)),pct(t(4),t(1)),ms(&p["stages"]["ray_trace"]["resident"]["p50_s"]),number(&p["local_peak_bytes"])/1048576.,number(&p["driver_max_sample_bytes"])/1048576.);
        println!("{row}");
        html.push_str(&row);
    }
    html.push_str("</table></div><h2>03　采集一致性</h2><p>以额外外层时间戳为分母，逐帧比较提交内层区间之和。两者共用 GPU 时钟。显存按每次分配或释放后的存活集合独立重算。固定镜头的采样倍率检查另跑三次，比较主光追中位数。</p><div><table><tr><th>项目</th><th>提交</th><th>最大差异</th><th>分配与释放事件</th><th>16 / 32 / 64 spp 耗时比</th></tr>");
    for (i, name) in names.iter().enumerate() {
        let c = &checks[i];
        let ratios = c["ratio"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|x| format!("{:.2}", number(x)))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_else(|| "—".into());
        writeln!(
            html,
            "<tr><td>{name}</td><td>{}</td><td>{:.4}%</td><td>{}</td><td>{ratios}</td></tr>",
            c["submissions"],
            number(&c["max_delta_pct"]),
            c["events"]
        )
        .unwrap();
    }
    html.push_str("</table></div><h2>04　同镜头原图</h2><p>点击图片查看原始分辨率。每个项目均取第一轮第 1 帧。逐帧校验使用未缩放的 PNG 文件。</p>");
    for (i, name) in names[..3].iter().enumerate() {
        writeln!(html, "<h3>{name}</h3><section>").unwrap();
        for (run, label) in [("before", "修改前"), ("full", "完整采集")] {
            let p = format!("runs/{run}-0/{i:03}/frames/000000.png");
            let (w, h) = image::image_dimensions(root.join(&p)).unwrap();
            writeln!(html,r#"<figure><a href="{p}"><img src="{p}" loading="lazy" alt="{name} · {label}"></a><figcaption>{label} · {w} × {h}</figcaption></figure>"#).unwrap();
        }
        html.push_str("</section>");
    }
    html.push_str("</main></html>");
    fs::write(root.join("comparison.html"), html).unwrap();
}
