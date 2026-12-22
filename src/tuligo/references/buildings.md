# Tuligo 建筑外观快速交付

适合已有资料能支持矩形外围柱廊的建筑。其他形制按模块复用 arch_parts 和 arch_intake，保留原有工程流程。缺少影响识别的关键构件时扩展组合器或如实降为研究模型。计时不能替代精度、版权、完整性和画面检查。


## 从原始资料建立柱廊模型

在独立工作目录中操作。先让模型阅读原文，再运行以下命令。第一条只返回候选、来源和冲突，不写参数文件。

```powershell
tuligo evidence dimensions.txt observations.txt --json
# 由设计者或 AI 依据原文编写 brief.json
tuligo check . --json
tuligo build . --revision auto --mode model --json
```

- `evidence` 保留长度原文、行号、归一化米值和从 0 开始的引用。短边与长边柱数只有明确包含转角才可合并。W、L、H 单独出现仅作候选，已标注的上层台基与外廓须分开处理。文字观察只在原始文本类文件中解析。对存在歧义、不同修订、扫描件或非标准表达的资料，应复核标注与图纸。
- `check` 检查来源、引用、尺寸冲突及假设，再返回可用的柱轴边距区间、柱距下限、柱径上界、屋顶剩余高度等。区间针对模板当前的几何限制。实际柱廊与内殿的三角面碰撞仍须在构建后检验。
- `envelope_basis` 写为 `base` 时，外廓指最下级台基，必须提供 `visual.envelope_m`。引擎按两个方向的半差除以阶数减一复核每步出挑。若外廓由屋顶等构件决定，使用 `overall`，以导出后网格的包围盒核验。
- 失败时读取 `issue.code`、`hint`、`locked` 和可用的修复选项。只改可追溯的错误和有依据的假设。遇到矛盾的锁定证据，先辨明来源或修订。程序不会代替设计者自动改值。预检不占用版本号，构建后的失败证据保存在原修订，`--revision auto` 选择空闲编号。
- `preflight.json` 记录生成时的约束结果。成品仍须查阅几何核验表、告警、预览和来源。自动核验只覆盖设定条件，无法证明未给出的尺寸符合真实建筑。

## 新项目

先在检索或看资料前执行 `tuligo start P`，P 是尚不存在的目录。使用已安装的 Python、NumPy、Sculta、Tuligo 的 Rust 运行时与资产。PDF 文字层依赖 PyMuPDF，DXF 依赖 ezdxf，HTML 依赖 BeautifulSoup。原文件和资料摘录表放在 P 根目录，保留来源定位与单位，摘录须标注人工转录。不能把人工录入说成自动看图。

用 `tuligo intake P/图纸.pdf --unit mm --out P/rows.json` 提取有位置的候选。仅在明确图纸默认单位时加 --unit。支持文字层 PDF、模型空间线性 DXF DIMENSION、TEXT、MTEXT、HTML 或 UTF-8 文本。DWG 先走 cad_intake。标注覆盖、无单位、多个版本和局部坐标要复核。隔离的纯数字可能是图号。无单位的连排数字、英制分数、扫描件、嵌套块和透视照片须单独解读。照片只作造型参考。已校正的平面影像可在 brief 的 calibration 提供 anchors 数组和 measurements 字典，各段给出 a 和 b 像素点，两条以上非平行控制段加实长 m，默认比例差异限 1%。未经确认不把这些比例当作实测。

已标注的柱高、柱径、建筑总高、台面标高、门洞与台基顶面尺寸可用 auto_fields 指定待绑定字段，例如 `"auto_fields":["column_h","diameter"]`。仅自动接受紧邻对应标签且有单位的读数；多处不一致时停止。候选序号见 suggested_fields。按资料含义把其他候选绑定到参数。bind 用来源 ID 加冒号和从 0 起的序号、唯一原文或定位，多个来源用数组，冲突停止。observed 记录由人或代理直接识读的事实及出处，assume 放推定值。confirm 独立转录关键长度，extra_checks 加独立图纸约束，参照 [工程核验](engineering.md)。未提供的造型参数列在 layout.json 的 defaults_assumed。示例为虚构参数，文档不携带案例模型。

```json
{
  "title":"柱廊测试",
  "sources":{"A":{"file":"survey.txt","ref":"示例测量表第 1 行，W 14 m L 26 m H 15 m D 1260 mm"}},
  "bind":{"width":"A:0","length":"A:1","height":"A:2","diameter":"A:3"},
  "observed":{"nx":[4,"正面数柱"],"ny":[7,"侧面含两端"]},
  "assume":{"deck":1.25,"column_h":8.5,"order":"doric","roof":"gable"},
  "confirm":{"width":14,"length":26},
  "notes":["标注未给出的构件按比例估算"]
}
```

P/brief.json 需要 width 和 length 表示上层台基宽、长，height 表示建模地面到屋面控制点，deck 为台面标高，column_h 含柱头，diameter 为柱身底端外径，nx 和 ny 含角柱。不同高度基准必须先换算。order 可选 doric、ionic、plain，flutes 为偶数，平滑取 0。可调整 steps、plinth_step、inset、entablature、cell_width、cell_length、cell_offset、doors、back_doors、door_width、door_height、arched、frieze、approach、approach_steps、approach_width。roof 可选 gable、attic 或 dome。dome_radius 和 dome_rise 控制球冠。坡面 slope_material 可选 tile 或 stone。open_bay 只产生深色门洞示意，组合器不建内部。其他细节从 tuligo.engine.arch_parts 独立调用，group 使用唯一 ID，开始新项目先 arch_mesh.reset()。单个进程一次组装一座建筑。

## 运行与验收

```powershell
tuligo build P --mode model --revision check
tuligo build P --revision full
```

model 仅为可选检查，preview 生成双机位小样，默认 full 为 3840 像素宽 256 spp 和 2880 像素宽 160 spp。使用新修订名，保留最初失败与用时。每个版本先封存资料、规则，后生成 Sculta 主体和参数化细部。重开 Building.glb 核查柱身直径、局部碰撞、正面和斜视的取样遮挡。有独立外廓控制时，应提供 visual.envelope_m 数组，按宽、长、高逐轴复核包含全部收边的成品。超出 2 毫米建模容差时在 envelope-failure.json 标出最外侧节点。容差只用于检验建模一致性。可用 visual.forbid 加构件 ID 对。默认在局部视线完全受挡时搜索邻近斜角，visual.lock_angle 关闭搜索。visual.angle、ratio、fill 调整镜头，visual.lights 按 Front 和 Corner 子项给出光源角度，visual.art 调整材质。不要改动已锁定机位。

检查 sightlines.json、bounds.svg、两张预览和局部原尺寸图。视线针对建筑选定节点，树冠采用近似投影，不能替代实际看图。warnings 需要复查，确有问题时另建版本。每个机位独立执行引擎的全量重算和封存核验。工作版本计时见 timing.json。build 只在本地生成工作文件，bundle 为空。用所需的完整 GLB、原需求和证据执行分级验收，步骤见 tuligo guide deliver。单独记录审图、修订、验收及打包用时。

## 直接交付柱廊花园

当场地匹配时，执行 tuligo build P --revision park01 --mode full --profile park --json。在第一次全尺寸光追前完成材质、植被、铺装和光照设置，无须先生成一套默认效果图。查看 timing.json 中各个视角的核验和告警。已有默认双机位版本可用 tuligo photo P/v1 P/park02 --profile park --full --json，复验执行 tuligo verify P/v1 P/park02 --json。不要在已经配置过 park 的场景上重复应用同一配方。
