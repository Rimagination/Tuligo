# 按用户选择的等级交付

若原始 intent 的 production.goal 是 visual 或 cinematic，使用 `tuligo deliver BUILD REVIEWED --intent ORIGINAL --check --json`，通过后将 `--check` 换成 `--output NEW.zip`。BUILD 是原生产目录，REVIEWED 是逐项审过该版本实际渲染、裁切和几何问题的 review.json 副本。核对原订等级，只有 delivered=true 后才能交付归档。详见[画面目标与镜头计划](direct.md)。下文独立复原版本的流程用于其他项目。

双路线任务用 `tuligo guide production`。schema 2 在下方每条 deliver 指令中都要加入 `--production BUILD --review PRODUCTION_REVIEW.json`，同时核验同一模型、所选成果、测量、源文件、Q 档与视觉复核。新版本的审阅重新开始。schema 1 保留原流程。

保存当前对话中已明确的用途、观看方式、建模等级、画面风格和优先级。只追问缺项，每次一个问题。用 `intent` 原样记录，禁止以默认值、进度、材料短缺或渲染速度替用户更改选择。原需求与版本存档保留。

| 选择 | 正式交付要求 |
|---|---|
| L1 概念级建模 | calibrated，核对主要体量、轮廓、空间关系，记录概括范围 |
| L2 标准级建模 | calibrated，核对比例、主要构件数量、连接、识别特征 |
| L3 精细级建模 | detailed，独立视角、逐件几何、开口和接缝、重点近景 |
| L4 高保真复原 | final，独立实物或历史资料、局部与几何双重核对、推定范围与终审 |
| L5 测绘级建模 | final，另需原始测绘文件、坐标基准、各尺寸公差与实测误差表 |
| FILM 影视级建模 | final，多角度设计依据、特写、材质与跨视角一致性审阅，不能用来证明历史原貌 |

用户指定更严格的目标时保留该目标。写实、专业摄影、电影感画面都要检查实际渲染。纯设计任务使用事先确认的图稿、比例或设计约束，明确标记设计来源。不要把根据待测模型生成的参考图作为独立依据。

## 从确认需求到交付

以下命令由助手在后台执行。将原需求文件路径写入 plan.json 的 intent。L1 到 L3 采用对应阶段，需看渲染时加 `--render`。L4、L5、FILM 走终审。

~~~powershell
tuligo reconstruct plan.json --check --target final --json
tuligo reconstruct plan.json rev1 --scene candidate.glb --target final --json
Copy-Item -LiteralPath rev1/observations.json -Destination reviewed.json
tuligo accept rev1 reviewed.json decision.json --json
tuligo deliver rev1 reviewed.json --intent intent.json --model candidate.glb --check --json
tuligo deliver rev1 reviewed.json --intent intent.json --model candidate.glb --output approved.zip --json
~~~

在复制观察表后实际查看每个视角的原图、对照、局部、必要的光追图和扫描疑点。对 features、views、findings、requirements 和适用的 film 逐一写观察依据。看不清的内容保留 pending，发现问题填 revise，不能批量填 pass。助手负责查证、修模和复测。只有用户明确改选才能新建另一个等级的需求。

每幅参考图可用 projection.include 指定本图确实画出的节点名称正则表达式，同时必须在 projection.basis 记录依据。如图纸分别描绘前殿与后殿，可为两组单独比对轮廓。投影范围纳入计划校验，规则、扫描、渲染和交付文件始终使用整模。不得为了提高分数移除失败构件。旧的机位、蒙版和容差保持不变。新增独立证据时保留原验收记录，另建系列。

L4 与 L5 的证据必须登记为 documented。正面略微俯仰不能核准进深。交付时要求至少一对不同来源图像的观测轴夹角在 45° 至 135° 之间，允许引入有出处的平面图或剖视图。此条件仅排除近似共轴视角，无法验证史料真伪和背面细节。对自由旋转项目另看模型的侧面与背面并据实记录推定项。

L2 的多部件模型需核对主要构件数量或环列，逐件检查覆盖情况。L4、L5 使用分件投影时，各图需能通过共同构件关联。采用统一基准的总平面或总立面交叉核对分组之间的相对尺寸和位置。程序只检查关联性，图中的锚点、尺度换算和可信度还需逐项核实。

## 判定结果

`accept` 记录阶段。只有 `deliver` 对照原始需求重新计算当前版本的结论，完成规则、投影和文件核对后，才允许建立只含受检文件的新包。检查过程不接受外部通过标志。成功的检查模式不创建文件。正式打包后确认 delivered、delivery_allowed 均为 true，approved_level 与原始选项一致，才可发出已核准内容。

仍需复核时返回码 2，输入损坏或版本变更时返回码 1，两者都不能交付。保留工作文件和未通过项，不发布成品链接或截图，不用性能、格式校验、生成图或口头保证代替验收。适合展示的创意任务可按 `tuligo guide render` 主动展示标注“未验收”的过程预览，不算成品或验收证据；用户不希望看过程时不展示。独立测试与诊断可汇报数据。受检包只自动收录该版本模型、规则、几何报告、视角对照、已有的受检渲染、需求与验收记录。额外的互动功能、接缝细节与史料解读依赖真实观察。命令不会验证文字陈述是否真实，也不能限制用户自行复制磁盘文件。
