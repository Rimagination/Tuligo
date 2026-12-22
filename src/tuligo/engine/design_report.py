"""Static review sheet. Use the receipts' actual preview paths and the native sample data."""
from html import escape
from pathlib import Path

from .studio import read


def _map(sight):
    cols, rows = sight["cols"], sight["rows"]
    if cols * rows == 1:
        sample = sight["samples"][0]
        hit = sample["blocker"]
        if hit:
            return f'<p>首个遮挡 · {escape(hit["node"])}　{hit["distance_m"]:.3f} m</p>'
        return '<p>路径畅通</p>' if sample["visible"] else '<p>路径畅通，目标在画幅外</p>'
    cells = []
    for i, sample in enumerate(sight["samples"]):
        blocker = sample["blocker"]
        if sample["in_frame"] is False:
            color, label = "#a6aaad", "画幅外"
        elif blocker:
            color = "#bd5738"
            label = f'{escape(blocker["node"])} · {blocker["distance_m"]:.3f} m'
        else:
            color, label = "#13766e", "可见"
        cells.append(f'<rect x="{i%cols}" y="{rows-1-i//cols}" width=".94" height=".94" '
                     f'fill="{color}"><title>#{i+1} {label}</title></rect>')
    return (f'<svg role="img" aria-label="目标面采样" viewBox="0 0 {cols} {rows}">'
            + ''.join(cells) + '</svg><p>首个遮挡统计　'
            + ('　'.join(f'{escape(k)} × {n}' for k,n in sight["blockers"].items()) or '无') + '</p>')


def write_review(root, report):
    rows = report["variants"]
    pieces = ["""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><link rel="icon" href="data:,">
<title>Tuligo · 设计验证</title>
<style>
body{margin:28px auto;max-width:1360px;width:94%;font:15px/1.75 "Microsoft YaHei",sans-serif;color:#173232;background:#f8f8f3}
h1,h2{font-family:"SimSun",serif;line-height:1.3}h2{border-top:1px solid #748887;padding-top:20px;margin-top:32px}
.row{display:grid;gap:16px;grid-template-columns:repeat(auto-fit,minmax(min(415px,100%),1fr))}
article{background:white;padding:14px;overflow-wrap:anywhere;break-inside:avoid}img,svg{width:100%;display:block}
svg{max-height:300px}strong{color:#13766e;font-size:21px}p{margin:.5em 0}small{color:#526469}
b{color:#a64128}a{color:#146760;text-underline-offset:4px}nav{border-bottom:2px solid #173232;padding-bottom:13px}
code{overflow-wrap:anywhere}h3{margin:.3em 0}figure{margin:0}footer{margin:22px 0}
</style><nav>Tuligo　/　Rust · GLB　　<a href="design.json">完整测量记录</a>　　<b>内部验证，未作建筑交付验收</b></nav>"""]
    pieces.append(f'<h1>{escape(Path(report["source"]).stem)} · 方案复核</h1>'
                  f'<p>{report["parts"]} 个网格构件　/　{len(rows)} 个版本　/　{report["cameras"]} 个机位'
                  f'　/　{report["renders"]} 张通过文件校验的试渲</p>')
    if report["review_required"]:
        pieces.append('<b>渲染不完整或存在待查项目，请查看批次报告。</b>')
    for warning in report["warnings"]:
        pieces.append('<p>'+escape(warning)+'</p>')
    for row in rows[1:]:
        pieces.append(f'<h2>{row["from"]} → {row["id"]}　·　{len(row["changed"])} 个构件变更</h2>')
        for change in row["changes"]:
            op = change["operation"]
            text = escape(" + ".join(op["nodes"]))
            if "axis" in op:
                i = "xyz".index(op["axis"])
                edge = int(op["edge"] == "max")
                before, after = change["before_m"], change["after_m"]
                text += (f'　{op["axis"].upper()} 轴外缘 {before[edge][i]:.4f} → {after[edge][i]:.4f} m'
                         f'　固定边 {after[1-edge][i]:.4f} m'
                         f'　跨度 {before[1][i]-before[0][i]:.4f} → {after[1][i]-after[0][i]:.4f} m')
            elif "restore" in op:
                text += '　恢复到 '+op["restore"]
            else:
                text += f'　平移 {op["move_m"]} m'
            pieces.append('<p>'+text+'</p>')
    for name, spec in report["study"]["sights"].items():
        pieces.append(f'<h2>视线 · {name}</h2><p>观察点 {spec["eye_m"]} m　目标中心 {spec["target_m"]} m'
                      f'　忽略构件 {escape(", ".join(spec["ignore"])) or "无"}</p>')
        if spec["cols"] * spec["rows"] > 1:
            pieces.append(f'<p>{spec["cols"]} × {spec["rows"]} 格中心采样。'
                          '<strong>■</strong> 可见　<b>■</b> 遮挡　灰色为画幅外。'
                          '横向为 +u，向上为 +v。比例仅指指定目标面采样点，未按立体角加权。</p>')
        pieces.append('<div class="row">')
        for row in rows:
            s = row["sights"][name]
            pieces.append(f'<article><h3>{row["id"]}　<strong>{s["visible"]} / {s["total"]}'
                          f'　{100*s["visible_fraction"]:.1f}%</strong></h3>{_map(s)}</article>')
        pieces.append('</div>')
    batches = {k: read(Path(v["report"]))["frames"] for k,v in report["batches"].items()}
    if batches:
        for name, job in report["study"]["request"]["views"].items():
            label = " · 夜景示意" if job.get("lighting") == "night" else ""
            pieces.append(f'<h2>同机位检查 · {name}{label}</h2><p>眼点 {job["shot"]["eye_m"]} m'
                          f'　焦距 {job["shot"]["lens_mm"]:.2f} mm　{job["spp"]} spp</p><div class="row">')
            for version, frames in batches.items():
                frame = frames.get(name)
                if not frame:
                    pieces.append(f'<article>{version} · 缺少已核验图像</article>')
                    continue
                preview = Path(frame["preview"]).relative_to(root).as_posix()
                pieces.append(f'<article><h3>{version}　<small>{frame["width"]} × {frame["height"]}　'
                              f'{frame["render_s"]:.2f} s</small></h3><img src="{escape(preview)}" '
                              f'alt="{version} / {name} 内部试渲"></article>')
            pieces.append('</div>')
    pieces.append('<footer>几何检查仅覆盖指定条件。视线按模型中的不透明三角面计算，'
                  '不模拟玻璃透射、衍射或人眼感知。图像用于开发复核，不能据此判断结构安全、实际日照或历史真实性。</footer></html>')
    path = root/"review.html"
    with path.open("x", encoding="utf8") as f:
        f.write("\n".join(pieces))
    return str(path)
