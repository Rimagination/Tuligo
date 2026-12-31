use super::*;
use std::fmt::Write as _;

const METRICS: [(&str, &str); 6] = [
    ("wall", "整次运行"),
    ("open", "设备初始化"),
    ("first", "项目首帧"),
    ("switch", "切换后首帧"),
    ("resident", "常驻渲染"),
    ("cpu", "后处理及 PNG"),
];
fn delta(now: &Value, base: &Value) -> Option<f64> {
    let b = base.as_f64()?;
    if b <= 0. {
        return None;
    }
    let d = 100. * (now.as_f64()? - b) / b;
    d.is_finite().then_some(d)
}
fn difference(a: &Value, b: &Value) -> Value {
    let mut result = json!({});
    for (key, _) in METRICS {
        for q in ["p50_s", "p95_s", "p99_s", "max_s"] {
            result[key][format!("{}_pct", q.trim_end_matches("_s"))] =
                json!(delta(&a[key][q], &b[key][q]));
        }
    }
    result
}
pub(super) fn changes(r: &Value) -> Value {
    let (a, b) = (&r["current"], &r["baseline"]);
    let mut result = difference(a, b);
    result["projects"] = Value::Array(
        projects(a)
            .enumerate()
            .map(|(i, p)| difference(p, &b["projects"][i]))
            .collect(),
    );
    result
}
fn projects(v: &Value) -> impl Iterator<Item = &Value> {
    v["projects"].as_array().into_iter().flatten()
}
fn ms(v: &Value) -> String {
    v.as_f64().map_or("—".into(), |x| measured(1000. * x))
}
fn pct(v: &Value) -> String {
    v.as_f64().map_or("—".into(), |x| format!("{x:+.1}%"))
}
fn rate_label(v: &Value) -> String {
    v["ratio"].as_f64().map_or("—".into(), |x| {
        format!("{:.1}%（{} / {}）", 100. * x, v["count"], v["observed"])
    })
}
fn n(v: &Value) -> String {
    v.as_u64().unwrap_or(0).to_string()
}
fn title(v: &Value) -> &str {
    v.as_str().unwrap_or("—")
}
fn source(r: &Value, base: bool) -> String {
    let (src, data) = if base {
        ("baseline_source", "baseline")
    } else {
        ("source", "current")
    };
    let run = r[data]["run"]
        .as_str()
        .map(|s| format!(" · {s}"))
        .unwrap_or_default();
    format!("{}{run}", title(&r[src]))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace(['\n', '\r'], " ")
}
fn md(s: &str) -> String {
    escape(s)
        .replace('|', "&#124;")
        .replace('[', "&#91;")
        .replace('\u{60}', "&#96;")
}
struct Document {
    html: bool,
    body: String,
}
impl Document {
    fn heading(&mut self, s: &str) {
        if self.html {
            let _ = write!(self.body, "<h2>{}</h2>", escape(s));
        } else {
            let _ = writeln!(self.body, "\n## {}\n", md(s));
        }
    }
    fn note(&mut self, s: &str) {
        if self.html {
            let _ = write!(self.body, "<p>{}</p>", escape(s));
        } else {
            let _ = writeln!(self.body, "{}\n", md(s));
        }
    }
    fn table(&mut self, head: &[&str], rows: impl IntoIterator<Item = Vec<String>>) {
        if self.html {
            self.body
                .push_str("<div class=\"scroll\"><table><thead><tr>");
            for h in head {
                let _ = write!(self.body, "<th>{h}</th>");
            }
            self.body.push_str("</tr></thead><tbody>");
            for row in rows {
                self.body.push_str("<tr>");
                for cell in row {
                    let c = if cell.ends_with('%') && cell.starts_with('+') {
                        "up"
                    } else if cell.ends_with('%') && cell.starts_with('-') {
                        "down"
                    } else {
                        ""
                    };
                    let _ = write!(self.body, "<td class=\"{c}\">{}</td>", escape(&cell));
                }
                self.body.push_str("</tr>");
            }
            self.body.push_str("</tbody></table></div>");
        } else {
            let _ = writeln!(
                self.body,
                "| {} |\n|---|{}",
                head.join(" | "),
                "---:|".repeat(head.len() - 1)
            );
            for row in rows {
                let _ = writeln!(
                    self.body,
                    "| {} |",
                    row.iter().map(|s| md(s)).collect::<Vec<_>>().join(" | ")
                );
            }
            self.body.push('\n');
        }
    }
}
fn overview(key: &str, label: &str, r: &Value) -> Vec<String> {
    let s = &r["current"][key];
    let mut row = vec![
        label.into(),
        n(&s["n"]),
        ms(&s["p50_s"]),
        ms(&s["p95_s"]),
        ms(&s["p99_s"]),
        ms(&s["max_s"]),
    ];
    if r.get("baseline").is_some() {
        let b = &r["baseline"][key];
        row.extend([
            n(&b["n"]),
            ms(&b["p50_s"]),
            pct(&r["changes"][key]["p50_pct"]),
            ms(&b["p95_s"]),
            pct(&r["changes"][key]["p95_pct"]),
        ]);
    }
    row
}
fn stage_name(f: &Value) -> &str {
    STAGES
        .iter()
        .find(|(k, _, _)| f["largest_stage"] == *k)
        .map_or("—", |s| s.1)
}
fn body(doc: &mut Document, r: &Value) {
    let a = &r["current"];
    let paired = r.get("baseline").is_some();
    doc.note(&format!(
        "当前  {}   ·   {} 轮   ·   {} 帧   ·   {} 个常驻样本",
        source(r, false),
        a["rounds"],
        a["frames"],
        n(&a["resident"]["n"])
    ));
    if paired {
        doc.note(&format!(
            "基线  {}   ·   {}",
            source(r, true),
            if r["matching_recorded_hashes"] == true {
                "归档中的对应 PNG 哈希全部相同"
            } else {
                "已核对帧序、画幅、采样及帧类型。请确认模型、镜头和硬件相同。"
            }
        ));
    }
    doc.heading("01    耗时分布 · 毫秒");
    let mut head = vec!["指标", "样本", "P50", "P95", "P99", "最大"];
    if paired {
        head.extend(["基线样本", "基线 P50", "P50 变化", "基线 P95", "P95 变化"]);
    }
    doc.table(&head, METRICS.iter().map(|(k, l)| overview(k, l, r)));
    doc.note("耗时变化为负表示缩短。P50 为中位数，P95 / P99 按升序向上取整选取。样本较少时高分位可能等于最大值。— 表示未记录、无样本或无法计算。");
    doc.heading("02    设备与管线");
    let reuse = |label: &str, v: &Value| {
        vec![
            label.into(),
            rate_label(&v["device"]),
            rate_label(&v["program"]),
            if v["scene_reuses"].is_null() {
                "—".into()
            } else {
                n(&v["scene_reuses"])
            },
            n(&v["post_only"]["n"]),
        ]
    };
    let mut rows = vec![reuse("当前", a)];
    if paired {
        rows.push(reuse("基线", &r["baseline"]));
    }
    doc.table(
        &[
            "范围",
            "切换时复用设备",
            "管线命中 / 查询",
            "沿用场景管线",
            "仅调色帧",
        ],
        rows,
    );
    doc.note("设备复用率只统计批内切换且有记录的首帧。管线命中率只统计显式查询，含首次创建。沿用现有场景管线不计入查询。");
    doc.heading("03    分项目表现 · 毫秒");
    let mut columns = vec![
        "项目",
        "常驻样本",
        "首帧 P50",
        "常驻 P50",
        "常驻 P95",
        "后处理 P95",
        "最大",
    ];
    if paired {
        columns.extend(["首帧 P50 变化", "常驻 P95 变化"]);
    }
    doc.table(
        &columns,
        projects(a).enumerate().map(|(i, p)| {
            let t = &p["resident"];
            let mut row = vec![
                if title(&p["label"]).is_empty() {
                    format!("项目 {i:03}")
                } else {
                    format!("{i:03} · {}", title(&p["label"]))
                },
                n(&t["n"]),
                ms(&p["first"]["p50_s"]),
                ms(&t["p50_s"]),
                ms(&t["p95_s"]),
                ms(&p["cpu"]["p95_s"]),
                ms(&t["max_s"]),
            ];
            if paired {
                let c = &r["changes"]["projects"][i];
                row.extend([pct(&c["first"]["p50_pct"]), pct(&c["resident"]["p95_pct"])]);
            }
            row
        }),
    );

    let long = a["long_frames"].as_array().unwrap();
    doc.heading(&format!("04    长帧定位 · {} 帧超过阈值", long.len()));
    if r["threshold_s"].is_number() {
        doc.note(&format!("固定阈值为 {} ms。", ms(&r["threshold_s"])));
    } else {
        doc.note("按项目、分辨率和采样数分组，超过中位数的两倍且超过中位数加六倍绝对偏差中位数时标记。每组至少 5 帧。");
    }
    doc.note(&format!(
        "未参与检测的常驻帧 {}，未归类的后续帧 {}。轮次、项目和帧号从 0 开始。",
        a["unscored"], a["unclassified"]
    ));
    if !long.is_empty() {
        doc.table(
            &["项目", "轮次", "帧号", "耗时 ms", "阈值 ms", "最大已测阶段"],
            long.iter().take(20).map(|f| {
                vec![
                    n(&f["project"]),
                    n(&f["round"]),
                    n(&f["frame"]),
                    ms(&f["elapsed_s"]),
                    ms(&f["threshold_s"]),
                    stage_name(f).into(),
                ]
            }),
        );
        if long.len() > 20 {
            doc.note("显示最慢的 20 个长帧，完整列表见 JSON。");
        }
    }
    let f = &a["slowest"];
    if !f.is_null() {
        doc.note(&format!(
            "最慢常驻帧   项目 {} / 第 {} 轮 / 帧 {}，共 {} ms。最大已测阶段为{}。{}",
            f["project"],
            f["round"],
            f["frame"],
            ms(&f["elapsed_s"]),
            stage_name(f),
            title(&f["advice"])
        ));
        let extra = &f["largest_increase"];
        if !extra.is_null() {
            doc.note(&format!(
                "同项目、同画幅和采样数下，{}增幅最大。该阶段中位数为 {} ms，本帧多用 {} ms。{}",
                title(&extra["label"]),
                ms(&extra["median_s"]),
                ms(&extra["extra_s"]),
                if extra["key"] == f["largest_stage"] {
                    ""
                } else {
                    title(&extra["advice"])
                }
            ));
        }
        if doc.html {
            chart(&mut doc.body, f);
        }
        doc.table(
            &["阶段", "该帧 ms", "常驻 P50", "常驻 P95", "常驻 P99"],
            STAGES.iter().map(|(k, l, _)| {
                let s = &a["stages"][*k];
                vec![
                    l.to_string(),
                    ms(&f["stages"][*k]),
                    ms(&s["p50_s"]),
                    ms(&s["p95_s"]),
                    ms(&s["p99_s"]),
                ]
            }),
        );
    }
    if a["profile"].is_object() {
        gpu_section(doc, a);
    }
    doc.heading("统计范围");
    doc.note("整次运行取清单 elapsed_s 或基准归档 wall_s，包含重叠的帧不重复相加。常驻统计排除项目首帧及仅调色帧。设备初始化仅统计有记录且未复用的首帧。");
    doc.note("光追与回传包含管线准备、辅助通道、主机等待及拷贝。Vulkan 分项仅在渲染时启用相应采集后可用。诊断建议依据阶段耗时，无法证明外部进程或硬件是根因。");
}
// Preserve short GPU passes and small allocations instead of printing 0.00.
fn measured(x: f64) -> String {
    if x > 0. && x < 0.01 {
        format!("{x:.6}")
    } else {
        format!("{x:.2}")
    }
}
fn mib(v: &Value) -> String {
    v.as_u64()
        .map_or("—".into(), |b| measured(b as f64 / 1048576.))
}
fn gpu_section(doc: &mut Document, a: &Value) {
    let g = &a["profile"];
    if let Some(stages) = g["cpu_stages"].as_object().filter(|s| !s.is_empty()) {
        doc.heading("CPU 后处理细分 · 常驻帧毫秒");
        let slow = &a["slowest"]["profile"]["cpu"]["stages_s"];
        doc.table(
            &["阶段", "样本", "P50", "P95", "P99", "最慢常驻帧"],
            stages.iter().map(|(key, v)| {
                vec![
                    key.clone(),
                    n(&v["n"]),
                    ms(&v["p50_s"]),
                    ms(&v["p95_s"]),
                    ms(&v["p99_s"]),
                    ms(&slow[key]),
                ]
            }),
        );
        doc.note(&format!("帧末工作缓冲区容量最大 {} MiB。queue 为任务等待。带 workers 的 PNG 分项为各条带并发任务耗时之和，不能和整帧时间相加。",mib(&g["workspace_peak_bytes"])));
    }
    doc.heading("05    Vulkan 硬件计时 · 毫秒");
    doc.note(&format!("采集 {} 帧，记录 {} 次提交，丢失 {} 次提交的时间戳，{} 帧计时不可用。主光追包含着色器内累积。外部降噪器内部工作不计入。",g["frames"],g["submissions"],g["lost"],g["unavailable"]));
    let slow = &a["slowest"]["profile"]["gpu"]["stages_s"];
    if let Some(stages) = g["stages"].as_object().filter(|s| !s.is_empty()) {
        doc.table(
            &[
                "阶段",
                "首帧 P50",
                "常驻样本",
                "常驻 P50",
                "常驻 P95",
                "常驻 P99",
                "最慢常驻帧",
            ],
            stages.iter().map(|(k, t)| {
                let w = &t["resident"];
                vec![
                    k.clone(),
                    ms(&t["first"]["p50_s"]),
                    n(&w["n"]),
                    ms(&w["p50_s"]),
                    ms(&w["p95_s"]),
                    ms(&w["p99_s"]),
                    ms(&slow[k]),
                ]
            }),
        );
        doc.table(
            &[
                "项目",
                "提交计时之和 P50",
                "首尾跨度 P50",
                "主光追 P50",
                "主光追 P95",
                "回读 P50",
            ],
            projects(a).enumerate().map(|(i, p)| {
                let t = &p["profile"];
                let ray = &t["stages"]["ray_trace"]["resident"];
                vec![
                    format!("{i:03}"),
                    ms(&t["sum"]["p50_s"]),
                    ms(&t["span"]["p50_s"]),
                    ms(&ray["p50_s"]),
                    ms(&ray["p95_s"]),
                    ms(&t["stages"]["readback"]["resident"]["p50_s"]),
                ]
            }),
        );
        doc.note("项目分项取常驻帧。提交之间可能有 CPU 准备和等待，首尾跨度包含这些空隙。最慢常驻帧按整帧耗时选取。");
    }
    if !g["local_peak_bytes"].is_number() {
        return;
    }
    doc.heading("06    显存峰值 · MiB");
    doc.table(
        &[
            "项目",
            "设备本地峰值",
            "非本地峰值",
            "驱动采样最大值",
            "释放后最多存活分配",
            "本地峰值构成",
        ],
        projects(a).enumerate().map(|(i, p)| {
            let m = &p["profile"];
            let parts = m["at_peak_bytes"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, b)| b.as_u64().unwrap_or(0) > 0)
                .map(|(k, b)| format!("{k} {}", mib(b)))
                .collect::<Vec<_>>()
                .join(" · ");
            vec![
                format!("{i:03}"),
                mib(&m["local_peak_bytes"]),
                mib(&m["nonlocal_peak_bytes"]),
                mib(&m["driver_max_sample_bytes"]),
                m["reset_max_live"]
                    .as_u64()
                    .map_or("—".into(), |x| x.to_string()),
                parts,
            ]
        }),
    );
    doc.note(&format!("批内设备本地峰值 {} MiB。按 Vulkan 实际分配字节追踪，构成取峰值时刻。驱动估计值每帧采样一次，可能遗漏瞬时峰值。",mib(&g["local_peak_bytes"])));
    if doc.html {
        doc.note(
            "按项目、轮次和帧号排列。橙线为每帧本地峰值，绿线为帧末存量，纵轴从零到批内峰值。",
        );
        let top = g["local_peak_bytes"].as_f64().unwrap_or(0.).max(1.);
        doc.body.push_str(
            r#"<svg viewBox="0 0 800 156" role="img" aria-label="项目显存峰值与帧末存量">"#,
        );
        let count = projects(a).count().max(1) as f64;
        for (i, p) in projects(a).enumerate() {
            let Some(series) = p["profile"]["curve_bytes"].as_array() else {
                continue;
            };
            let left = i as f64 * 800. / count + 8.;
            let _ = write!(doc.body, r##"<text x="{left}" y="149">{i:03}</text>"##);
            for (key, color, width) in [("peak", "#cc652f", 5), ("end", "#087868", 2)] {
                let _ = write!(
                    doc.body,
                    r#"<polyline fill="none" stroke="{color}" stroke-width="{width}" stroke-linecap="round" points=""#
                );
                for (j, v) in series.iter().enumerate() {
                    let x = left
                        + j as f64 * (800. / count - 16.)
                            / series.len().saturating_sub(1).max(1) as f64;
                    let y = 126. - 118. * v[key].as_f64().unwrap_or(0.) / top;
                    let _ = write!(doc.body, "{x:.2},{y:.2} ");
                    if series.len() == 1 {
                        let _ = write!(doc.body, "{x:.2},{y:.2} ");
                    }
                }
                doc.body.push_str("\"/>");
            }
        }
        doc.body.push_str("</svg>");
    }
}
pub(super) fn markdown(r: &Value) -> String {
    let mut d = Document {
        html: false,
        body: "# Tuligo · 渲染性能诊断\n\n".into(),
    };
    body(&mut d, r);
    d.body
}
fn chart(out: &mut String, f: &Value) {
    out.push_str(
        r#"<svg viewBox="0 0 720 200" role="img" aria-label="最慢常驻帧各阶段耗时占整帧比例">"#,
    );
    for (i, (key, label, _)) in STAGES.iter().enumerate() {
        let y = 15 + 27 * i;
        let w = f["stages"][*key]
            .as_f64()
            .zip(f["elapsed_s"].as_f64())
            .filter(|(_, t)| *t > 0.)
            .map_or(0., |(s, t)| 440. * (s / t).clamp(0., 1.));
        let fill = if f["largest_stage"] == *key {
            "#cb592e"
        } else {
            "#087868"
        };
        let _ = write!(
            out,
            r##"<g transform="translate(0,{y})"><text x="0" y="4">{label}</text><rect x="136" y="-7" rx="3" width="440" height="12" fill="#e8eeec"/><rect x="136" y="-7" rx="3" width="{w:.2}" height="12" fill="{fill}"/><text x="714" text-anchor="end" y="4">{} ms</text></g>"##,
            ms(&f["stages"][*key])
        );
    }
    out.push_str("</svg>");
}
pub(super) fn html(r: &Value) -> String {
    let mut d = Document {
        html: true,
        body: include_str!("header.html").into(),
    };
    let a = &r["current"];
    for (key, q, label) in [
        ("wall", "p50_s", "整次运行 · P50"),
        ("switch", "p50_s", "项目切换 · P50"),
        ("resident", "p95_s", "常驻帧 · P95"),
        ("cpu", "p95_s", "后处理 · P95"),
    ] {
        let v = &a[key][q];
        let _ = write!(
            d.body,
            "<div><span>{label}</span><strong>{}</strong> {}</div>",
            ms(v),
            if v.is_number() { "ms" } else { "" }
        );
    }
    d.body.push_str("</section></header><main>");
    body(&mut d, r);
    d.body.push_str("</main></body></html>");
    d.body
}
