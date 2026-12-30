# 依据核验与旧项目

## 按依据核验与常规创作

新建模任务使用 `tuligo guide production` 和 `tuligo intent --production`。仅当维护旧项目时沿用旧版五项记录。一般讨论、检查、性能测试或已有资产的单独渲染不需要建模问答。助手在后台准备文件，全程通过当前对话工作。

先辨别必须保持的事实与允许设计的范围。按已明确的目标选择分支，不从文件扩展名猜测。仅在有实质分歧时追问。比如用户明确要原创花盆，直接用 text，若要匹配已有托盘，保留接口测量依据。设计原创沙发无需用户提供图片。

- 精确路线。engineering 处理批准的工程参数与图纸，replica 处理实物，survey 处理测绘，history 处理历史时期。登记版本、坐标、单位、来源与工况，冻结尺寸和公差，建模后从导出的 GLB 复测净尺寸、位置、数量与派生量。逐构件核对局部、遮挡和冲突。重要推定待核，生成图不能当作实测或史料。
- 创意路线。text 按文字原创，sketch 保留手绘轮廓并深化，concept 按多视角设定建模。先确定剪影、比例、材质语言和可补全处，再构建实体。用户没有参考图时可以直接设计，不要求补图或尺寸。要给模型做影视级终审时另按已授权范围建立独立设计依据。禁用生图时遵守限制。
- 混合项目。原工程母版、历史复原、创作版分别存档。先尝试镜头或灯光调整。用户允许另做表现版本后用 master 派生，明确禁改项和授权，重验所交的每项结果。创作结论不回写到母版。
- 在五项选择之外，按原话记录交付模型、静帧、视频中的一项或多项。需要图片或视频时才确认 Q1 快速预览、Q2 精致展示、Q3 商业级、Q4 影视级。模型等级、画面质量、艺术风格互相独立。优先级 fast 也不能代替 Q1。每次只呈现一个缺失项，收到回复后将已明确的字段一起保存。不得要求用户学习编码。
- 在生产计划里关联独立的 reconstruction 计划，或另对同一 GLB 运行 reconstruct。先做 `produce PLAN --check --json`，再用 `produce PLAN NEW --json`。生成 review.json 时默认待审。依据原画、三维实体、净尺寸和实际交付镜头逐项写复核副本。检查 Q4 前后裁切、视频切点、特写与运动连续性。失败后只改有证据或有授权的内容，另建版本复验。

## 在对话中用苏格拉底式提问确定建模目标

直接在当前对话中了解需求。不要生成、打开或发送收集需求的网页，也不要要求用户填写表格、复制提示词或导出文件。用于查看成品的三维展示页与此无关。

每次新建、重建或改变建模目标时，先从上下文提取用户已明确的选择。**只追问缺失、含糊或冲突的内容，每轮只问一个最影响结果的问题。** 用户一次说清多项时全部采纳，根据新回答调整下一问。无需复述、报编码或重复确认。五项、分支和适用的交付要求都已明确就直接建模。

1. 优先澄清会改变模型的分歧。例如用户说“做个圆明园大水法”，先问“你想展示今天的遗址，还是喷泉运转时的历史原貌？”如果已指定历史原貌，跳过这一问。
2. 根据答案追问具体场景。例如对方说“给游客介绍，还要绕到背面看”，就记住展示用途和自由旋转。下一问可围绕建模标准，解释石雕近看需要的细节，以及哪些构件能按史料逐项核准。
3. 用宿主对话内的选择工具或自然语言提问，提供清楚的选项并允许自由描述。用户难以选择时用具体的观看效果解释差别。可以建议，不能用推荐值、历史偏好、命令行默认值或沉默替用户选择。尤其不能从画面风格推定建模标准。

下表仅供助手在内部核对。不要一次发出五个问题或整张表。问到某一项时保留该项的完整选择范围。

| 必选项 | 用用户的语言提问 | 可选内容 |
|---|---|---|
| 用途 | 做好的模型主要用在哪里？ | 模型展示、游戏场景、科研分析、工程设计、产品展示、广告宣传 |
| 观看方式 | 观众主要会怎么看它？ | 远景、正常观察、近距离观察、局部特写、自由旋转 |
| 建模标准 | 你希望这个模型达到什么制作标准？ | L1 概念级建模（快速呈现整体形态）、L2 标准级建模（比例准确、主要构件完整）、L3 精细级建模（经得起近距离观察）、L4 高保真复原（严格对照实物、照片或史料）、L5 测绘级建模（满足实测尺寸和公差要求）、FILM 影视级建模（按多视角设定制作，支持影视特写） |
| 画面风格 | 最终希望看到怎样的画面？ | 白模、建筑沙盘、工程展示、写实效果图、专业摄影、电影感画面、风格化写实、三维卡通、动漫赛璐璐、手绘、黏土定格、低多边形、自定义 |
| 交付偏好 | 希望先看小样，还是优先完善成品？ | 快速预览、质量与效率平衡、质量优先 |

- “做一个用于广告的祈年殿，镜头推到檐下，电影感画面，质量优先”先区分真实复原和创作版。确认尚未说明的建模标准与交付要求。快速预览不降低已选标准。缺资料时先主动找依据，不能私下降级或把核图工作交给用户。
- 用户要求记住偏好时，按宿主能力和授权记录其适用范围。新任务中只用记忆推荐选项，用户明确指定沿用时再采用。遵守独立盲测和不使用历史记录的要求。
- 纯检查、单独渲染已有模型，或按已确认需求做局部修正时，直接执行。若修改影响原有选择，只澄清受影响的项。

## 按指定设计图验收的 FILM 与生成图

这一节只适用于明确要求匹配设计图或原有的非逐镜验收项目。新项目若明确要求此标准，记录 `--goal reference`。按画面目标逐镜审查时，设计图可辅助推敲比例，无需为核验尺寸强制生成多视图。

- 「影视级建模」选 `--level FILM`，验收对象是三维模型对同一套美术设定的还原程度。「电影感画面」选 `--style cinema`，只决定摄影与光影。两项独立。旧称「电影级建模」和「电影级表现」分别对应这两项，无需用户重选。只说「电影级」时结合语境澄清，例如“希望按多张设计图做出经得起特写的三维细节，还是已有的模型只需要电影感打光？也可以两者都选。”已明确的一项不重复问。
- 史料缺失且会改变主要造型时，让用户决定如何处理。例如“背面没有可靠图像。你希望保留未考证的部分，还是允许用生图模型补画背面，另做影视级设计版？”可保留两条任务。原定 L4、L5 的标准和验收记录不能因资料缺失、进度或画面效果自动切换。另做设计版时复用已确认的用途、观看方式等，另存需求、参考和版本。
- 选定 FILM 后读 `tuligo guide film`。按 `intent.json` 的 `film.shots` 先锁定有依据的构件、数量、比例与禁止改动项。复用合适的现有设计图，缺少角度时用宿主生图工具生成主设定图，再以同一张主图为视觉参考补侧面、斜视、关键特写。自由旋转要补背面。用户明确要先看图时在此展示并等选定。没有生图能力时说明所缺资料，不能虚构已生成或已核准的图。
- 逐图检查跨视角矛盾，保留已知事实，修改有冲突的设计图。分开记录史料、推定和创作。登记参考图时用 `--origin documented`、`concept` 或 `generated`，配合 `--source` 说明出处。禁止把生成图、其衍生图或模型自身的渲染当成独立实物证据。
- 按下方流程搭建真实三维几何，先白模多机位校形，再做构件、材质和镜头。不得用平面贴图或生成图冒充可旋转模型或模型成片。对照模型特写、侧背面与中性光视图，填写终审中的 `film` 栏。只有同一交付模型的 `decision.json` 为 `stage=final` 且无待复核项，才可称影视级建模验收通过。必须注明美术设计范围与历史证据边界。

## Apply confirmed choices

Record the original wording with `tuligo intent "request" --production --branch BRANCH --use USE --view VIEW --level LEVEL --style STYLE --priority PRIORITY --product PRODUCT --output intent.json --json`. Repeat --product for multiple outputs and add --quality for stills or video. Save --lock, --freedom, --focus and --direction when relevant. Update missing choices using --from-file and a new output. Validate them against the conversation. Never make the user manage the record.

- When matching a real subject, link the file with `"intent":"intent.json"` in plan.json. Add `features` for every requested and visually distinctive attribute, tied to actual tests. Compare silhouettes, relationships, openings and details before polishing light. Check each feature, the requested viewing distance, materials and deliverables. If evidence is missing, try other permitted sources, report gaps and label any partial result. Never deliver a quick sample as the completed task.
- For original designs and simple concepts, use the confirmed intent and dimensioned design drawings as the evidence for the selected level. Draft previews are not final deliverables; creative process previews may be shown under the rules above. Apply the same delivery check to every graded modeling request. For a pure inspection or render of an existing asset, go directly to that tool.

## Recreating a real object or matching a design

Use the Tuligo reconstruction workflow for graded modeling. Read `tuligo guide fidelity` and `tuligo guide deliver`. The CLI validates the recorded evidence. You are responsible for viewing it and sourcing independent measurements.

1. Find and inspect the actual photos or drawings and check they depict the intended subject and version. Gather other angles and close-ups as needed. Keep sources, scale, lens and occlusion limits. Use `tuligo reference front.jpg front-ref --mask foreground.png --shot camera.json --source "source and view"` per view. View check.png, including internal holes and gaps. Never use the candidate to produce its own acceptance masks.
2. Use `tuligo reconstruct --example` as a syntax example. Replace all example values. Establish proportions, assembly, sections, curvature and scale independently. Declare expected components, dimensions and relationships in the contract, including occupied spans and intentional openings with grid. Give each view local tests for critical edges and regions. Run `tuligo reconstruct plan.json --check --json` before modeling. Add --target final to both commands for final review. Use a separate calibrated study for single-view work. Resolve evidence gaps. If blocked, explain the specific missing evidence and the work possible at a lower grade. Do not silently substitute guessed geometry or a studio preview.
3. Run `tuligo reconstruct plan.json rev1 --recipe assembly.json --json`. Allow only sourced ranges on adjustable continuous geometry. Use `--scene input.glb` for a custom builder. Review the saved input analysis, history, measurements, scan, quality and each view's full and local comparisons. Check for missing parts even when global overlap is high. Fix unavailable measurements, structural mistakes or unmodeled features at the source. Rebuild in a fresh directory with `--previous rev1`; keep cameras and tests fixed. Start a new series for changed evidence. A search limit or lack of improvement leaves failed checks open.
4. Inspect full renders, references and local crops from every view. Check overall layout on a common scale when individual drawings show different parts of one scene. Record a specific observation per feature, facet, requirement and finding in a copy of observations.json. Run `tuligo accept rev1 reviewed.json decision.json --json`. Resolve blockers and review each revised model. A production stage, even final, never grants delivery. Follow the mandatory deliver check below. Report remaining assumptions, unverified surfaces, measurements and the approved grade.

## 正式交付规则

以下独立 reconstruct 流程适用于依据核验和原本约定这一流程的既有记录。

用户选定的建模等级是交付下限。建模、复原、修改后交成品时一律先读 `tuligo guide deliver`。同一任务保存最初确认的需求和等级，后续复核必须引用它。用户未表态时继续在对话里逐项提问，不能用默认值。任何等级都不得因赶时间、模型能力、参考资料缺失或用户选择快速预览而自动降低。只有用户明确改选后才能建立新任务记录，原任务及未通过记录继续保留。

1. 对同一份完整 GLB 做 `reconstruct`，按原等级核对每个重点、视角、造型、风格和交付项。L4、L5、FILM 的正式交付使用 `--target final`，L4/L5 只采用可追溯的独立史料、照片或测绘。看过原图、模型和各张局部对照后逐项填写 observations 副本，禁止批量填通过。运行 `accept` 存档。
2. 新任务先运行 `tuligo deliver REV NOTES --intent ORIGINAL --model MODEL --production NEW --review REVIEWED --check --json`。旧版 schema 1 记录省略 production 和 review。失败、检查中断、未安装该命令或等级不明时只报告进度、差距与缺少的具体资料，继续查证、修正、复测。不要交付模型、成片、交互页、压缩包或把测试图片当成成果。创意任务可按主入口的创意模型展示规则主动展示过程预览，其他任务须经用户明确请求；均须标明未验收，不能算交付。
3. 只有同样参数改为 `--output NEW.zip` 后返回 `delivered=true`、`delivery_allowed=true` 且 `approved_level` 与用户原选一致，才能交付该包及其中核验过的内容。不得绕过命令直接发工作目录、另写打包脚本、交付另一版或沿用旧决定。模型、证据、渲染或需求变动后重新验收。独立的性能报告和检查结果可单独汇报，不附未通过的模型。
