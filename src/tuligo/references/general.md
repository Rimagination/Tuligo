# 通用建模与核验

用 JSON 构件建模、基于照片复原或比较多版模型时先看 `tuligo guide reconstruction`。已有模型可直接 `tuligo trace input.glb new_project` 光追，或 `tuligo scan input.glb --report findings.json` 排查构件异常。inspect 的 coverage 逐件区分实测与未测，支持显式必查项、ring 和 radial。

## 单件或任意场景快速入口

各入口可单独使用。自有建模、核验和渲染流程照常工作。静态 GLB 为嵌入式三角网格，世界工程坐标为 glTF 的 (X, −Z, Y)，单位米。

```text
tuligo preview input.glb draft.png --width 640
tuligo preview input.glb final.png --width 1920 --samples 2
tuligo validate input.glb --image final.png --report qa.json --json
tuligo inspect --schema
tuligo inspect --example size > rules.json
tuligo inspect input.glb rules.json measured.json --quality --json
```

以上都是独立示例。按图纸改写 rules.json 的节点名和期望值，不能把实测值当成验收标准。`--schema KIND` 返回字段类型、含义和示例，`--example KIND` 只输出完整规则 JSON。应用附加约束时可用 coplanar 比较同向外廓面，也可用 bevel 检查任意轴向截面内的 45 度切边。预览输入和规则都不要求特定建筑或构件模板。

validate 使用内置 Khronos glTF Validator 2.0.0-dev.3.10 和本地 Node.js，不联网。没有 Node 时标为未测。另查同一图元内的闭合体朝向、边、退化面、属性和外廓，单独声明最低点时用 --ground 0 --tolerance 0.0001。精确坐标焊接，开放曲面、跨图元拼缝和有意的内腔需人工判断。--image 只测可解码性和亮度范围，不验证画面对应关系。inspect 的规则报告与 validate 的质量报告分别留档。--quality 让命令同时汇总两者。退出码 2 要求复核，1 表示执行异常。没有声明的设计约束不会自动获证。

preview 用 Rust 正交软件光栅器和阴影贴图。首次通过已准备好的 Cargo 离线构建，后续仅检查改动；不缓存模型或图片。默认双面展示，支持顶点色、内嵌 PNG/JPEG 的基础色、法线和金属粗糙度贴图，按 TEXCOORD_0 重复采样。透明、复杂材质扩展、动画、外链纹理、精确相机标定需另选合适的管线。--azimuth 和 --elevation 控制相机角度，--light 控制光源方位角，均以度计。--no-floor 关闭背景地面。--replace 明确允许覆盖目标 PNG。输入原件始终保留。

从已有成果开始，按需要选择一个入口。无需按顺序执行所有命令。无需识别调用方的模型名称或能力等级。

| 已有内容 | 最短操作 | 交付边界 |
|---|---|---|
| 任意来源的静态 GLB | `tuligo inspect part.glb --json` | 只清点对象数、三角面和世界轴外廓，passed 为 null |
| GLB 与项目规则 | `tuligo inspect part.glb checks.json audit.json --json` | 对所有声明的规则实测，完整报告留在磁盘。若有封存记录，用 --lock contract.lock.json，核对原件再加 --sources originals |
| 已有核验报告 | `tuligo report audit.json --rule Seat --json` | 读取历史快照，不对当前文件重新背书。省略 --rule 只看摘要 |
| 自定义参数和边界 | `tuligo check dimensions.json --json` | 不运行任何建模器。需要可调整区间时才加 --assist |
| 原始标注 | `tuligo evidence sheet.txt --profile generic --json` | 只给可追溯的原文、位置、米值和待复核记录。没有柱数、屋顶等模板要求 |
| 矩形外围柱廊 | `tuligo build P --revision auto --mode model --json` | 已有完备 brief.json 时直接构建；需先校验可用 check P。专用说明见 buildings |
| 自定义场景与着色 | `tuligo guide render` | 复用自己的造型与生成器，依场景约定准备 GLB 与镜头、材质文件 |

## 三种信息分开处理

- 有依据的尺寸、用户确认的约束和项目验收条件是硬要求。验收失败要明确报告。只允许基于原始证据另建修订，切勿为了通过而改阈值。
- 对艺术风格、建模策略、内部实现和优化方法不设固定偏好。仅项目明确要求时检查封闭性、对称性、拓扑、细分预算等具体属性。当前内置网格核验项以 engineering 和 replay 为准；超出支持范围时单列待复核内容。
- 需要辅助时才展开建议。先描述实际冲突，按来源区分可改假设和已知值。多个设计同时成立时保留选择权。不要在正常流程中预读所有文档、递归打印目录或逐项重读已通过的检查。

## 自定义参数

下面是一条虚构的零件配合尺寸要求。尺寸单位按各字段声明，参数名可以自定。此例只做尺寸算术。

```json
{
  "profile": "generic",
  "parameters": {
    "outside": {"value": 0.12, "unit": "m", "source": "零件图 A"},
    "wall": {"value": 12, "unit": "mm", "source": "初选厚度", "assumed": true}
  },
  "constraints": [
    {"id": "bore", "terms": {"outside": 1, "wall": -2}, "unit": "mm",
     "min": 100, "max": 110, "source": "配合件接口要求"}
  ]
}
```

内径等于外径减去两倍壁厚，实算 96 mm，超出指定范围。加 --assist 后，固定其他参数得到可选壁厚 5 至 10 mm。引擎不会替调用方选值。若存在互不相关的冲突，independent_failures 给出单改此参数无法解决的其他冲突数。no_interval 表示单改该值无可行区间，不能推定多参数也无解。

- 长度支持 m、cm、mm、in、ft，角度支持 deg、rad，另有 count 和 ratio。每条约束只能组合量纲相同的参数，terms 为非零数值系数。min、max 至少给一个，均为闭边界。精度要求由项目显式写入区间。通用求解只处理标量线性关系，不替代非线性或结构分析。
- 参数默认锁定。也可以用 `"sources":{"D":{"file":"sheet.txt","ref":"第1行"}}` 声明同目录原件，长度参数使用 `{"ref":"D:0","unit":"mm"}`。引用参数一律锁定，索引从零开始。advisory 为 true 的参数规则只提示复核，不约束可行区间。
- --limit 只控制问题摘要条数，默认 4，不改变规则的执行范围。几何报告的 review 按原有严格口径保留，命令返回 2 时可直接查看 issues。通过合同核验不表示全部造型或未声明尺寸已经检验。
- 静态 GLB 需为内嵌单缓冲区的三角网格。清点允许重复显示名。按名称核验时节点需可唯一寻址。骨骼、形变与动画请在独立副本中烘焙目标姿态，保留原始可编辑模型。只核验 GLB 不要求采用任何特定建模器。
- evidence 自动作出柱廊候选提示的条件是资料出现短边、长边柱数两种标注。可用 --profile generic 禁用该推断，或 --profile colonnade 显式选择柱廊提取。提示本身不会启动建模器。
- 对柱廊资料中的多个修订，可明确 bind 的选定引用并增加 `"selections":{"width":{"ref":"D:1","reason":"按已批准的修订 B 取值"}}`。引用必须真实存在、标签吻合且与绑定相同。选择及其他候选进入 preflight.json，仍须满足独立 confirm 与成品检查。
