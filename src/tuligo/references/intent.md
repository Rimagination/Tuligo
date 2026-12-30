# 说清建模需求

先确定观众应该看到什么，再选择核验方式。按画面目标审片使用 `--production --goal visual`，让宿主结合上下文传入 style、level 和 view。只有成片才记录 Q 档。按图纸与原始证据复核用 `--goal reference`。详见[画面目标与镜头计划](direct.md)。旧项目沿用原有记录与验收约定。

新任务用 `tuligo intent --production`。先读 `tuligo guide production`。在既有五项外，保存分支、成果范围、可创作和禁改的内容。需要静帧或视频时选择画面质量。用 `next_question` 确认当前缺项。普通 `intent` 保留原五项兼容模式，旧项目按原始记录复核。

下面的 target 是制作阶段目标。正式交付另须执行 `tuligo guide deliver` 所述的等级检查。L4、L5 和 FILM 的正式交付须完成终审。缺省选项、未闭合的要求或更换模型都不能获得交付许可。

告诉助手对象、用途和最想看清的地方。例如“用 Tuligo 复原这把椅子，拉近能看清扶手弧度，先给我白模”。已有参考图时，说清楚是借鉴质感、复制外形，还是两者都要。没有偏好时可以直接说对象。助手负责找出关键特征。

## 苏格拉底式提问

直接在对话里澄清建模目标。先提取已经明确的内容，每轮只问一个最影响结果的问题。收到回答后，更新所有已明确的选择，再决定下一问。不要一次列出五个问题，不需要用户填写表格或打开网页。

例如，用户说“做一把展厅里的椅子，镜头要推近扶手”。展示用途和近距离观看已经明确。问建模标准时，可以结合这把椅子说明“近看能看清接缝”和“按照片逐段核对扶手弧度”会怎样影响制作。用户如果在回答里同时指定白模，就跳过画面风格。所有适用的选择明确后直接执行。

## 助手在后台记录已确认的选择

```powershell
tuligo intent "这把椅子用于展示，近看扶手，按照片高保真复原，白模，质量优先" --use display --view near --level L4 --style clay --priority quality --focus 扶手弧度 --output intent.json
tuligo intent --from-file intent.json --json
```

第一条命令把对话中已明确的选择写入新文件，供复原计划引用。第二条读取已有记录。用户无需编辑或传递这些文件。

CLI 以本地关键词推断常见中英文表达，不读取图片。智能体结合语境、实际参考图和图纸理解用户原话，在建模前请用户选择未明确的项目。返回的 basis 记录各项来自显式选择、原话线索还是默认值。原始请求始终保留。用 --from-file 加选项生成新文件可修正判断。--focus 传入完整特征列表，每个特征用一次。一个输出需要两种相互冲突的风格时，分成两项展示要求并分别复核。

| 选择 | 选项 | 作用 |
|---|---|---|
| 用途 | --use display / game / research / engineering / product / campaign | 展示、游戏、科研、工程、产品、宣传 |
| 主要观看方式 | --view far / normal / near / macro / orbit | 远景、日常、近看、特写、交互 |
| 建模标准 | --level L1 / L2 / L3 / L4 / L5 / FILM | 概念级建模、标准级建模、精细级建模、高保真复原、测绘级建模、影视级建模 |
| 画面风格 | --style clay / miniature / technical / realistic / photo / cinema | 白模、建筑沙盘、工程展示、写实效果图、专业摄影、电影感画面 |
| 其他风格 | --style stylized / cartoon / anime / painted / stopmotion / lowpoly / custom | 风格化写实、三维卡通、动漫赛璐璐、手绘、黏土定格、低多边形、自定义 |
| 交付 | --priority fast / balanced / quality | 先看小样、平衡、质量优先 |

CLI 对普通模型默认建议 L3，远景、游戏或沙盘可建议 L2。这些建议不能代替用户选择。建模标准独立于画面风格。快速预览保留用户指定的几何目标。自主设计可沿用 model、inspect、preview 或 trace。纯检查、渲染已有模型及 未附需求文件的旧计划可以继续使用原流程。

影视级建模用 `--level FILM`。先读 `tuligo guide film`，按同一套多视角设定检查几何、特写和材质，最低目标为 final。只需要电影感画面时用 `--style cinema`，保留原建模标准。史料不足时可以建议另做 FILM 版，等用户选择，不替换已确认的复原任务。

## 建模标准

你希望这个模型达到什么制作标准？

| 编码 | 选项 | 英文名称 | 重点 |
|---|---|---|---|
| L1 | 概念级建模 | Concept Modeling | 快速呈现整体形态 |
| L2 | 标准级建模 | Standard Modeling | 比例准确、主要构件完整 |
| L3 | 精细级建模 | Detailed Modeling | 经得起近距离观察 |
| L4 | 高保真复原 | High-Fidelity Reconstruction | 逐项对照实物、照片或史料 |
| L5 | 测绘级建模 | Survey-Grade Modeling | 按实测尺寸和公差核对 |
| FILM | 影视级建模 | Film-Quality Modeling | 按多视角设计图核对，支持影视特写 |

FILM 是单独的制作标准。选择 L4 或 L5 后，仍可搭配电影感画面，保留原有验收要求。

## 复原任务如何验收

先用 `tuligo guide fidelity` 建立独立照片、机位、图纸尺寸、局部区域与构件关系。运行 `tuligo reconstruct --example` 查看基础计划。下面是可合并到基础计划顶层的两个字段。假设 intent.json 来自 `tuligo intent "按图还原面板，白模" --focus 上沿 --output intent.json`，示例引用的 front、top 与 dimensions 来自基础计划。多方向验收仍需补充真实的第二个视图。

```json
{
  "intent": "intent.json",
  "features": {
    "上沿": {
      "source": "图纸 A 正面上沿和尺寸标注",
      "regions": [["front", "top"]],
      "rules": ["dimensions"]
    }
  }
}
```

- 需求文件相对 plan.json 定位，也可内嵌。助手从实物证据补齐特征表，覆盖用户指明的项目，不能只照抄关键词。按构型、尺寸、细部、材质、环境、摄影逐项判断哪些与任务有关。可见特征从实际资料提取，禁止用候选模型反推验收条件。
- 每个特征要有来源并链接已声明的测量规则或局部区域。弧度需要带 edge 的局部轮廓测试，数量需 count 或 ring，间距需 gap、row、ring 或 position。非轮廓纹饰要查看真实渲染局部与原图。关联内容是否合理、来源是否真实仍由审阅者判断。
- L1、L2 若进入复原流程，最低目标为 calibrated。L3 起需列出关键特征、至少两个独立方向，最低为 detailed。L4 和 L5 还须把关键特征关联到局部视图。选择写实、专业摄影或电影感画面的 L4、L5 项目目标为 final，需要渲染对照和终审。纯几何的 detailed 不能证明材料或摄影已达标。其他任务可显式选更高目标。
- 采集图像用 `reference --origin documented` 标记有出处的实物或历史资料，用 `concept` 标记美术设计稿，用 `generated` 标记生图模型生成及其衍生图。后两者不能放入 L4、L5 的验收视图。旧版未标注来源类别的参考图仍可用于原有流程，需人工核实出处。
- L5 另需在计划顶层写入 `"survey":{"document":"survey.pdf","datum":"基准点 A","rules":["dimensions"]}`。提供实际测绘文件，将所有尺寸规则列入 rules 并逐项填写正数 tol_m。文档、测量基准和规则只验证存在与一致性。不得把目标等级或检查通过当成测绘认证。
- 运行 `tuligo reconstruct plan.json --check --json`。缺资料时先找可用依据。只有单向资料时可以单列观察稿，保留原需求的缺口。通过预检后用 `tuligo reconstruct plan.json rev1 --recipe assembly.json --json` 或 --scene。核对缺件、间距、曲线和视觉表达，修正后用 --previous 复验。需求、机位、资料或规则变化需另开系列。
- 查看对照与局部图，在 observations.json 副本中逐项填写 features、views 和 findings，每项记录 status 及具体 note。运行 `tuligo accept rev1 reviewed.json decision.json --json`。pending 和 revise 会阻止细化任务通过，未通过时继续修正或说明具体限制。CLI 退出码 2 表示需复核，1 表示输入或执行异常。没有引用需求的计划仍保持原先的目标默认值。
- 交付前将实际模型、近景、交互预览、摄影图等与 deliverables 逐项核对。这个清单指导助手执行，命令本身不会生成任意对象或审核每项交付物。
