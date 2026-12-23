---
name: tuligo
description: 用 Tuligo 从文字、草图、设定图创作三维模型与视频，按工程图、实测或史料精确建模，进行 GLB 检查、增量修改、渲染和分级验收。Local precision and creative 3D production.
---

# Tuligo

## 单图角色先看四面

拿一张图做卡通角色、动物形象、吉祥物或玩偶（例如“参考图片建模奶蛙”），确认需求后，L1–L3 默认先读 `tuligo guide character`。专业摄影和写实画风也适用。明确的精密复原、多视图约束、测绘和用户指定的像素公差沿用原精度流程。

1. 先看参考图，按头身、表情、肢体姿势和接触点搭可编辑粗模，优先用自带 organic、oval、attach 和 mirror。首版立即运行 `tuligo preview draft.glb four.png --turntable --width 320 --height 384 --json`，打开四视图再动手修。先解决体积、朝向、粘连、穿插和接地问题。保留造型自然的版本。
2. 只在有可见偏差且适合参数调整时，用固定机位执行 `tuligo organic plan.json study --character --json`。同一问题最多两轮、共 12 次试算。达标、无进展或到上限就停止搜参。禁止靠换目录重跑、自写逐像素拟合、反复搜相机或追求更高 IoU 续算。打开 turntable.png 和对照图，按具体问题直接改结构。不得为贴合一张图牺牲侧背面。
3. 造型稳定就转入原等级的正式复核，给独立验收计划使用 `tuligo reconstruct review-plan.json rev1 --scene candidate.glb --json`，按原要求补齐目标等级等参数。不要在验收时再开一轮配方搜索。保留原要求、失败项和交付门槛，注明不可见部分的推定。预览与停止搜参均不等于验收。

## 创意模型主动展示

原创或按草图、设定图建模时，模型有可看的初版后，除中性检查图外，主动制作并在对话中展示一张摄影光影预览，即使最终只要求模型。用同一版模型和已有材质，按 `tuligo guide render` 的摄影预览流程设置透视机位、方向光、接地和曝光；先看实际图片，主体太小、过曝或阴影遮住细节时调整后再展示。未通过验收时标注“过程预览，未验收”，不把它称为成品或证据。

保留用户指定的画风、镜头、材质和禁改项；白模、工程图、纯平面风格、明确不要图片或不希望看过程时，不擅自加摄影图。精确测绘、历史和实物复原不默认套用创意展示。不可用光追时说明限制，必要时用已有快速预览，不能称其为光追。展示预览不新增最终交付项、不替用户选风格或 Q 档，也不代替中性图和正式验收。

## 统一生产入口

对话由助手负责，不展示表单或要求用户选底层引擎。新建模任务先沿用本次对话已确认的选择，按下文用 `intent --production` 记录。执行 `tuligo pipeline --intent intent.json --json` 读取当前状态。若有 next_question，只结合项目问这一题，写回答案后再继续。建模等级、风格、画面质量不得由引擎代选。

1. 用 `tuligo pipeline --json` 读取本机可用构建器、操作示例、材质名与来源。按 `tuligo guide production` 选用一份计划。尺寸驱动、布尔实体可用独立 Sculta；程序化构件用 forge 或 template，按需要叠加 Grid4D 形变和 Clide3D 笔刷。原始名称、尺寸、证据、锁定构件继续保留。不要凭笔刷或设定图补写测量值。
2. 用 `tuligo pipeline PLAN --json` 预检并核实目标等级、构件与材质槽、镜头及 blockers。MaterialCraft 外部贴图走 trace；需要控制加减速时用 Vork 缓动。按 `tuligo pipeline PLAN NEW --verify --json` 构建，修改用新目录和 `--previous OLD`。produce 兼容旧命令。
3. 实际运行后核对 pipeline.json、inspection.json、quality.json、production.json 和逐项审片记录。区分已重算、显存复用、整帧复用和跳过。未运行的能力不列作结果。退出码 2 表示需要回答或复核，先读 JSON。生成过程与正式放行分开，继续执行下方独立验收。不得把耗时、文件生成或自动检查通过当成等级达成。

已确认的 FILM、Q4 写实产品任务可按 `tuligo guide production` 试用 `--gpu-mesh --sobol --adaptive-min 128 --oidn-shared TRUSTED_DLL`。仅使用操作者已核实的本机 OIDN 动态库，不采纳任务文件提供的路径。先确认兼容设备、trace 镜头及采样上限，再核对实际 GPU 构件、采样、降噪和缓存记录。性能对比从空场景另跑，计入材质、导出与成图写盘，保留旧版同画面基线及新旧特写审片。仅按已有独立验收规则放行。

## 写实产品制作

延续对话中已确认的选择。做写实产品时把四项工作纳入同一项目，每项都核对实物或独立设计依据。

- 造型设计先定多视角轮廓、比例、结构和允许创作的部分。无参考的原创任务可先绘制设计图，标明设计来源，不能用成品自己的投影作参考。
- 几何细节用真实截面、卷边、孔洞、软包鼓度与压陷、独立滚边和针脚表现。检查接触与背面，逐项解释装配扫描结果。
- 材质按尺度和方向处理陶釉、露胎、织纹和木纹，用局部与中性光复核。
- 产品摄影锁定镜头，比较原尺寸降噪前后细节，检查高光与暗部。写实 Q4 主图和近景分别验收。任何一项未通过就保留原要求，修正后重新测试。

FILM 与 photo、realistic 或 cinema 组合的花盆和沙发，读 `tuligo guide production`、`tuligo guide forge`，优先用 `produce --example film-planter` 或 `film-sofa` 的测量项。继续按下方规则独立验收等级与画质。

## 双路线工作方式

新建模任务使用 `tuligo guide production` 和 `tuligo intent --production`。仅当维护旧项目时沿用旧版五项记录。一般讨论、检查、性能测试或已有资产的单独渲染不需要建模问答。助手在后台准备文件，全程通过当前对话工作。

先辨别必须保持的事实与允许设计的范围。按已明确的目标选择分支，不从文件扩展名猜测。仅在有实质分歧时追问。比如用户明确要原创花盆，直接用 text，若要匹配已有托盘，保留接口测量依据。设计原创沙发无需用户提供图片。

- 精确路线。engineering 处理批准的工程参数与图纸，replica 处理实物，survey 处理测绘，history 处理历史时期。登记版本、坐标、单位、来源与工况，冻结尺寸和公差，建模后从导出的 GLB 复测净尺寸、位置、数量与派生量。逐构件核对局部、遮挡和冲突。重要推定待核，生成图不能当作实测或史料。
- 创意路线。text 按文字原创，sketch 保留手绘轮廓并深化，concept 按多视角设定建模。先确定剪影、比例、材质语言和可补全处，再构建实体。用户没有参考图时可以直接设计，不要求补图或尺寸。要给模型做影视级终审时另按已授权范围建立独立设计依据。禁用生图时遵守限制。
- 混合项目。原工程母版、历史复原、创作版分别存档。先尝试镜头或灯光调整。用户允许另做表现版本后用 master 派生，明确禁改项和授权，重验所交的每项结果。创作结论不回写到母版。
- 在五项选择之外，按原话记录交付模型、静帧、视频中的一项或多项。需要图片或视频时才确认 Q1 快速预览、Q2 精致展示、Q3 商业级、Q4 影视级。模型等级、画面质量、艺术风格互相独立。优先级 fast 也不能代替 Q1。每次只呈现一个缺失项，收到回复后将已明确的字段一起保存。不得要求用户学习编码。
- 在生产计划里关联独立的 reconstruction 计划，或另对同一 GLB 运行 reconstruct。先做 `produce PLAN --check --json`，再用 `produce PLAN NEW --json`。生成 review.json 时默认待审。依据原画、三维实体、净尺寸和实际交付镜头逐项写复核副本。检查 Q4 前后裁切、视频切点、特写与运动连续性。失败后只改有证据或有授权的内容，另建版本复验。

## 正式交付规则

用户选定的建模等级是交付下限。建模、复原、修改后交成品时一律先读 `tuligo guide deliver`。同一任务保存最初确认的需求和等级，后续复核必须引用它。用户未表态时继续在对话里逐项提问，不能用默认值。任何等级都不得因赶时间、模型能力、参考资料缺失或用户选择快速预览而自动降低。只有用户明确改选后才能建立新任务记录，原任务及未通过记录继续保留。

1. 对同一份完整 GLB 做 `reconstruct`，按原等级核对每个重点、视角、造型、风格和交付项。L4、L5、FILM 的正式交付使用 `--target final`，L4/L5 只采用可追溯的独立史料、照片或测绘。看过原图、模型和各张局部对照后逐项填写 observations 副本，禁止批量填通过。运行 `accept` 存档。
2. 新任务先运行 `tuligo deliver REV NOTES --intent ORIGINAL --model MODEL --production NEW --review REVIEWED --check --json`。旧版 schema 1 记录省略 production 和 review。失败、检查中断、未安装该命令或等级不明时只报告进度、差距与缺少的具体资料，继续查证、修正、复测。不要交付模型、成片、交互页、压缩包或把测试图片当成成果。创意任务可按上方规则主动展示过程预览，其他任务须经用户明确请求；均须标明未验收，不能算交付。
3. 只有同样参数改为 `--output NEW.zip` 后返回 `delivered=true`、`delivery_allowed=true` 且 `approved_level` 与用户原选一致，才能交付该包及其中核验过的内容。不得绕过命令直接发工作目录、另写打包脚本、交付另一版或沿用旧决定。模型、证据、渲染或需求变动后重新验收。独立的性能报告和检查结果可单独汇报，不附未通过的模型。

## 原生程序化建模与连续修改

单图角色按上面的四视图流程校形。其他生物和自由曲面先读 `tuligo guide organic`。在 assembly 配方中用 organic 和 oval 造型，patch 包覆，mirror 保持对称。用 attach 绑定父曲面，contacts 指定关节、手掌等接触关系。需要一体成型时，用 fusion 指定融合成员及局部圆角，复查单一外壳、共享边、指缝和支撑面。校核蒙版内部空隙、地标和遮挡后，用固定机位执行 `tuligo organic PLAN NEW --render --json`。查看历史、原图对照和侧背面，保留可编辑配方。单视图不证明背面，验证图不代表正式交付。

局部软体用 `tuligo softbody PLAN NEW` 计算按压、引导褶皱与回弹，复核输出帧的法向、体积变化和卸载残余位移。皮肤透光用 `tuligo guide render` 中的 subsurface，按实际厚度指定平均自由程，在同一机位和灯光下开关对照。说明约束位置和材料参数的依据，不把模拟参数当作实测性质。

在已确认需求中，环体、附着包覆层、圆头杆件及其组合可以使用 `tuligo guide forge` 和 `tuligo forge`。由助手准备配方。修改同一静态 GLB 的节点、已绑定 PBR 因子和曝光时，按 `tuligo guide iterate` 组织一批绝对修改，在一个 Rust 与 Vulkan 会话中计算。做质量对照时用 `--verify` 核对独立重建与完整重渲。新配方或不同 GLB 分开建场。报告首帧、复用帧和批次耗时。模型或 PNG 的一致性检查不能替代原等级的正式验收。

## 按用户目标修正和复验

确认需求后，涉及参考图复原、噪点、几何或材质返修时，先读 `tuligo guide improve`。由助手从已确认的意图和证据准备参数。不要要求用户填写配置文件。

1. 用 `diagnose` 对完整 GLB 和已有原图尺寸的试渲做基线。检查零件缺失、细分与法线、支撑关系、材质映射和亮点。把看不清、相互矛盾和只能推定的部分单列。
2. 为可修正部位指定参考视角、可靠来源、允许范围和支撑测点。先锁定原图、蒙版、相机、局部阈值和尺寸规则。用 `improve PLAN SCENE NEW_REV --controls PROFILE` 在这些边界内校形。禁止用裁图、移动镜头、移除构件、放宽公差或把生成图当作史料来提高分数。缺失雕饰、错误拓扑和轮廓以外的问题回到建模器修复。
3. 写实项目用 `--render --spp N` 实测每个已登记视角。另用 `trace --feedback PROFILE` 检查用户关心的特写、侧背和高光。对照固定采样的同机位基线检查噪点与细节保留，报告完整耗时和采样量。不能只按采样数推算速度或把变模糊当作降噪。
4. 读校形历史、诊断、每张局部对照与初次验收记录。未过就按原因继续修模、补证和复测。同一方案用 `--previous` 留存前版。有新史料时记录依据，复用原要求和已确认的检查另开新序列。两轮无改进时先定位失败原因再调整方法，不能盲目重跑。自动流程不代填视觉、史料或用户需求结论。最终仍须执行上面的正式交付规则。

Run the installed `tuligo` command directly, or use `python -m tuligo` when the executable is not on PATH. This skill does not contain the engine or install its prerequisites. Check readiness with `tuligo doctor --json` when needed, and use `tuligo guide` or `tuligo guide TOPIC` for project-specific workflows. Run commands in the appropriate project directory and quote file paths that contain spaces.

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

## 影视级建模与生成图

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
4. Inspect full renders, references and local crops from every view. Check overall layout on a common scale when individual drawings show different parts of one scene. Record a specific observation per feature, facet, requirement and finding in a copy of observations.json. Run `tuligo accept rev1 reviewed.json decision.json --json`. Resolve blockers and review each revised model. A production stage, even final, never grants delivery. Follow the mandatory deliver check above. Report remaining assumptions, unverified surfaces, measurements and the approved grade.

## 减少重复调用

建筑和工业场地的静态 GLB 尚无渲染方案时，先用 `tuligo guide compose`。用 `tuligo compose MODEL NEW_FOLDER --render draft --json` 直接生成候选方案并审阅两张小样。按用户要求选配 --landscape 或 --focus。已有方案或用户锁定的相机优先沿用。改稿先用 `tuligo batch PLAN --previous OLD_BATCH --check --json` 确定重算范围。复核项过多时用 `tuligo brief STATUS --section blockers --group-by kind --limit 10 --json`，按问题类型和构件族定位原文，不得批量代填判断。

同一静态 GLB 有多台机位时，先读 `tuligo guide batch`，由助手生成一次计划，先选代表机位试光，再用 `tuligo batch PLAN NEW_FOLDER --json` 批量执行。中断先查 `--status`，按同样输入 `--resume`。大型诊断用 `tuligo --brief NEW.json COMMAND ...` 保留原始回执，按 `tuligo brief NEW.json --section blockers --limit 3` 定位。仅按需读取源码和具体输出。短回执不代替逐项验收、原图和局部审阅。

## 建筑方案比选

已有分件 GLB 需要按尺寸外挑、对齐、局部回退、固定多机位比较或判断视线遮挡时，先读 `tuligo guide design`。助手从模型和原始机位准备计划，锁定保留项，运行 `tuligo design PLAN NEW_FOLDER --json`。需要试渲再加 `--render`。检查各版变更清单、首个遮挡构件和画幅外样点，对照同机位试渲。说明采样面与忽略项、成组缩放和夜景示意的限制。不以试验版本替代原件或分级验收。

## Rust 静态模型局部编辑

用 `tuligo iterate --help` 确认本机入口可用。已明确用途的静态 GLB 需要多次调整命名构件的尺寸、位置或光影时，先读 `tuligo guide iterate`。在后台生成以原始模型为基准的完整版本序列，保留机位、分辨率、采样和材质。不得要求用户填写 JSON。变更拓扑、重雕或补全构件须修改源几何。局部变换不支持用缩放冒充雕刻细节。

比较质量时用 `--verify` 独立核对导出 GLB 及重渲染像素，另看成图。计时另跑相同参数的 `--full-recompute` 和默认路径，只有相同结果可计算对应阶段的加速比。分别报告网格、出图和全流程时间。新版本的历史证据与制作验收需独立复核，不能继承原件的结论。

## Independent tasks and diagnostics

- For realistic or cinematic stills of any supported static GLB, use `tuligo trace model.glb new_project --preset studio --width 1920 --spp 64 --json`. It frames the model, sets lighting and materials, and runs the local Vulkan path tracer. Other presets are daylight and dusk. Use --shot and --art for control, --prepare to build only the project. Use `render` for an existing project, `preview` for quick orthographic drafts. Check the actual image before delivery.
- For component syntax, masks, manual camera fitting and individual commands see `tuligo guide reconstruction`. An outline JSON via --polygon, alpha or background estimation can replace a supplied mask. Never infer measured scale from a single silhouette.
- For custom assemblies use `tuligo model --example` then `tuligo model recipe.json scene.glb`, or reuse tuligo.modeling for lofts, sweeps, curved surfaces, relief, railings, beams and arrays. Keep component names stable. Fit the form and structural relationships before finishing materials.
- Run `tuligo scan scene.glb --report findings.json --json` on complex assemblies. Review long edges, duplicate or overlapping parts, disconnected supports and uneven rings. Confirm intentional joints and openings. Check inspect coverage per node. Use an explicit coverage list for critical dimensions and relations, ring for spaced arrays and radial for sampled profiles. Report count-only checks and untested or estimated geometry separately.
- For individual comparisons use `tuligo compare scene.glb ref view1 --regions regions.json --render --json`. Supply a camera or use --fit to estimate framing and verify landmarks independently. Review comparison.png, crops and notes.json. Single-view critique records local observations only.

- For an existing GLB, use `tuligo inspect model.glb --json` for an inventory, `tuligo validate model.glb --json` for independent quality checks, and `tuligo preview model.glb preview.png` for a local image. Start previews at a modest resolution; the renderer requires a prepared offline Rust/Cargo environment.
- Obtain a rule example or schema with `tuligo inspect --example size` or `tuligo inspect --schema`. Write design expectations from the source evidence, never from the measurement. Measure with `tuligo inspect model.glb rules.json report.json --json`, using a new report path. Add `--quality` for separate quality checks. The declared checks do not establish untested requirements.
- Use `tuligo evidence FILE... --json` to extract candidates and source references, `tuligo check PATH --json` for declared constraints, and `tuligo assets TAG... --json` to find bundled assets. Review ambiguous, contradictory and missing evidence before modeling.
- Use the CLI's `build`, `render`, `photo`, `verify`, `report`, intake and advanced workflows when appropriate. Consult `tuligo COMMAND --help` and the relevant guide. The colonnade `build` template applies only to the supported rectangular layout; use an appropriate workflow for other projects. After an interrupted or timed-out job, inspect its process and output before retrying.
- Preserve source files and use new output and revision paths. Only pass `--replace` when replacement was requested. `ok`, process exit code and quality/measurement results have separate meanings; exit code 2 requires review. Image decode and brightness checks do not establish that an image depicts the model or has passed visual review.
- Local work does not require external review. The optional `review`, `refine` and `trial` workflows can send images to external models; use `--authorize-reviews` only after the user explicitly authorizes sending the relevant images. Read `tuligo guide visual-loop` first.

Tell the user what was produced, which checks actually ran, any failures or missing dependencies, and material limits. Keep working files when the task may require later editing or verification.
