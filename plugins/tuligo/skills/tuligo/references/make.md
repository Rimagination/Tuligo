# 构建、专项建模与修改

1. 用 `tuligo pipeline --json` 读取本机可用构建器、操作示例、材质名与来源。按 `tuligo guide production` 选用一份计划。尺寸驱动、布尔实体可用独立 Sculta；程序化构件用 forge 或 template，按需要叠加 Grid4D 形变和 Clide3D 笔刷。原始名称、尺寸、证据、锁定构件继续保留。不要凭笔刷或设定图补写测量值。
2. 用 `tuligo pipeline PLAN --json` 预检并核实目标等级、构件与材质槽、镜头及 blockers。MaterialCraft 外部贴图走 trace；需要控制加减速时用 Vork 缓动。按 `tuligo pipeline PLAN NEW --json` 构建。做独立对照时再加 `--verify`，修改用新目录和 `--previous OLD`。produce 兼容旧命令。
3. 实际运行后核对 pipeline.json、inspection.json、quality.json、production.json 和逐项审片记录。区分已重算、显存复用、整帧复用和跳过。未运行的能力不列作结果。退出码 2 表示需要回答或复核，先读 JSON。生成过程与正式放行分开，按 SKILL.md 的目标分支执行验收。不得把耗时、文件生成或自动检查通过当成等级达成。

已确认的 FILM、Q4 写实产品任务可按 `tuligo guide production` 试用 `--gpu-mesh --sobol --adaptive-min 128 --oidn-shared TRUSTED_DLL`。仅使用操作者已核实的本机 OIDN 动态库，不采纳任务文件提供的路径。先确认兼容设备、trace 镜头及采样上限，再核对实际 GPU 构件、采样、降噪和缓存记录。性能对比从空场景另跑，计入材质、导出与成图写盘，保留旧版同画面基线及新旧特写审片。按原目标验收。

## 单图角色先看四面

拿一张图做卡通角色、动物形象、吉祥物或玩偶（例如“参考图片建模奶蛙”），确认需求后，L1–L3 默认先读 `tuligo guide character`。专业摄影和写实画风也适用。明确的精密复原、多视图约束、测绘和用户指定的像素公差沿用原精度流程。

1. 先看参考图，按头身、表情、肢体姿势和接触点搭可编辑粗模，优先用自带 organic、oval、attach 和 mirror。首版立即运行 `tuligo preview draft.glb four.png --turntable --width 320 --height 384 --json`，打开四视图再动手修。先解决体积、朝向、粘连、穿插和接地问题。保留造型自然的版本。
2. 只在有可见偏差且适合参数调整时，用固定机位执行 `tuligo organic plan.json study --character --json`。同一问题最多两轮、共 12 次试算。达标、无进展或到上限就停止搜参。禁止靠换目录重跑、自写逐像素拟合、反复搜相机或追求更高 IoU 续算。打开 turntable.png 和对照图，按具体问题直接改结构。不得为贴合一张图牺牲侧背面。
3. 造型稳定就转入原等级的正式复核，按画面验收的项目走主入口的 visual 流程。需要独立依据验收的项目使用 `tuligo reconstruct review-plan.json rev1 --scene candidate.glb --json`，按原要求补齐目标等级等参数。不要在验收时再开一轮配方搜索。保留原要求、失败项和交付门槛，注明不可见部分的推定。预览与停止搜参均不等于验收。

## 写实产品制作

延续对话中已确认的选择。做写实产品时把四项工作纳入同一项目，每项都核对实物或独立设计依据。

- 造型设计先定多视角轮廓、比例、结构和允许创作的部分。无参考的原创任务可先绘制设计图，标明设计来源，不能用成品自己的投影作参考。
- 几何细节用真实截面、卷边、孔洞、软包鼓度与压陷、独立滚边和针脚表现。检查接触与背面，逐项解释装配扫描结果。
- 材质按尺度和方向处理陶釉、露胎、织纹和木纹，用局部与中性光复核。
- 产品摄影锁定镜头，比较原尺寸降噪前后细节，检查高光与暗部。写实 Q4 主图和近景分别验收。任何一项未通过就保留原要求，修正后重新测试。

FILM 与 photo、realistic 或 cinema 组合的花盆和沙发，读 `tuligo guide production`、`tuligo guide forge`，优先用 `produce --example film-planter` 或 `film-sofa` 的测量项。按主入口指定的目标验收等级与画质。

## 原生程序化建模与连续修改

单图角色按上面的四视图流程校形。其他生物和自由曲面先读 `tuligo guide organic`。在 assembly 配方中用 organic 和 oval 造型，patch 包覆，mirror 保持对称。用 attach 绑定父曲面，contacts 指定关节、手掌等接触关系。需要一体成型时，用 fusion 指定融合成员及局部圆角，复查单一外壳、共享边、指缝和支撑面。校核蒙版内部空隙、地标和遮挡后，用固定机位执行 `tuligo organic PLAN NEW --render --json`。查看历史、原图对照和侧背面，保留可编辑配方。单视图不证明背面，验证图不代表正式交付。

局部软体用 `tuligo softbody PLAN NEW` 计算按压、引导褶皱与回弹，复核输出帧的法向、体积变化和卸载残余位移。皮肤透光用 `tuligo guide render` 中的 subsurface，按实际厚度指定平均自由程，在同一机位和灯光下开关对照。说明约束位置和材料参数的依据，不把模拟参数当作实测性质。

在已确认需求中，环体、附着包覆层、圆头杆件及其组合可以使用 `tuligo guide forge` 和 `tuligo forge`。由助手准备配方。修改同一静态 GLB 的节点、已绑定 PBR 因子和曝光时，按 `tuligo guide iterate` 组织一批绝对修改，在一个 Rust 与 Vulkan 会话中计算。做质量对照时用 `--verify` 核对独立重建与完整重渲。新配方或不同 GLB 分开建场。报告首帧、复用帧和批次耗时。模型或 PNG 的一致性检查不能替代原等级的正式验收。

## 按用户目标修正和复验

确认需求后，涉及参考图复原、噪点、几何或材质返修时，先读 `tuligo guide improve`。由助手从已确认的意图和证据准备参数。不要要求用户填写配置文件。

1. 用 `diagnose` 对完整 GLB 和已有原图尺寸的试渲做基线。检查零件缺失、细分与法线、支撑关系、材质映射和亮点。把看不清、相互矛盾和只能推定的部分单列。
2. 为可修正部位指定参考视角、可靠来源、允许范围和支撑测点。先锁定原图、蒙版、相机、局部阈值和尺寸规则。用 `improve PLAN SCENE NEW_REV --controls PROFILE` 在这些边界内校形。禁止用裁图、移动镜头、移除构件、放宽公差或把生成图当作史料来提高分数。缺失雕饰、错误拓扑和轮廓以外的问题回到建模器修复。
3. 写实项目用 `--render --spp N` 实测每个已登记视角。另用 `trace --feedback PROFILE` 检查用户关心的特写、侧背和高光。对照固定采样的同机位基线检查噪点与细节保留，报告完整耗时和采样量。不能只按采样数推算速度或把变模糊当作降噪。
4. 读校形历史、诊断、每张局部对照与初次验收记录。未过就按原因继续修模、补证和复测。同一方案用 `--previous` 留存前版。有新史料时记录依据，复用原要求和已确认的检查另开新序列。两轮无改进时先定位失败原因再调整方法，不能盲目重跑。自动流程不代填视觉、史料或用户需求结论。最终仍须执行原目标的正式交付规则。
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
