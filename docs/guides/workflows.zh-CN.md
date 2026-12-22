# Tuligo 进阶工作流

本页保留精确建模、创意建模、批量出图和桌面集成的详细命令。先按[首页](../../README.md)安装，或直接阅读[可运行案例](../../examples/README.md)。

## 统一生产入口

新版统一入口为 `tuligo pipeline --json`。通过对话确认任务后，执行 `tuligo pipeline task.json --json` 预检，再用 `tuligo pipeline task.json v1 --verify --json` 构建。参见[生产入口与示例](../../src/tuligo/references/production.md)、[原生形变与笔刷](../../src/tuligo/references/forge.md)、[模块来源与范围](../../src/tuligo/engine/runtime/src/integrations/integrations.json)和[本地回归实验](../../experiments/pipeline_study.py)。三份 MIT 许可文本随 Rust 源码保留。Sculta 由本机独立安装，MaterialCraft 使用现有带来源记录的贴图。

[双路线生产指南](../../src/tuligo/references/production.md) 说明如何从设计、测绘与历史资料，或原创文字、草图与多视角设定进入三维制作。两条路线共用 Rust 几何、Vulkan 材质与渲染、GLB 复测及版本管理。模型标准、画面风格与 Q1 到 Q4 画面质量分别选择。

写实产品摄影可参考 [FILM 花盆与沙发实验](../../experiments/film_study/README.md)。独立多视角设计图约束造型，Rust 生成陶器与缝制软包，Vulkan 生成材质，锁定摄影机后做主图、特写和中性背面复测。`produce --example film-planter` 和 `film-sofa` 提供对应的构件测量示例。单独选择模板不授予 FILM 或 Q4。

用户选择的建模标准决定正式交付条件。只有 [分级交付检查](../../src/tuligo/references/deliver.md) 通过后，`tuligo deliver` 才会创建正式压缩包。独立建模、检查、渲染和测速只产生工作文件。`tuligo iterate` 支持静态 GLB 的 Rust 局部变换和 Vulkan 场景复用。

参照[自动诊断、参考图校形、自适应渲染及复验](../../src/tuligo/references/improve.md)，用 `tuligo improve` 保留每次调整和重渲结果，自动复算已选等级的要求。视觉和史料判断仍须逐项复核。

```powershell
tuligo iterate original.glb edits.json edited-scene --shot shot.json --width 1680 --spp 24 --verify --json
```

开发和复核用的 [局部编辑指南](../../src/tuligo/references/iterate.md) 包含变换坐标、独立复算及测速方法。普通用户直接在对话里描述希望修改的部位即可。

## Agent 批量出图与短回执

建筑和工业场地只有静态 GLB 时，可用 `tuligo compose site.glb study --landscape --render draft --json` 生成材质映射、布景和全局及局部机位，并先看两个小样。改稿时 `tuligo batch revised.json --previous run1 --check --json` 会先列出可以沿用的机位和需要重算的数量。详见[从静态模型生成初稿](../../src/tuligo/references/compose.md)。

已有 GLB 和多台相机时，先用 `tuligo batch plan.json --check --json` 检查输入。用 `tuligo batch plan.json run1 --json` 串行出图并记录逐图用时。中断后先查 `--status`，再用 `--resume` 续跑。大报告可用 `tuligo brief status.json --json` 提取结论与未决项数量。见[批处理与回执](../../src/tuligo/references/batch.md)。

## 建筑方案比选

对已有分件 GLB，`tuligo design` 支持固定一侧修改跨度、构件对齐、单项回退、指定视点和目标面的遮挡分析。加 `--render` 后，同一组相机和光照条件用于所有版本，输出图像校验记录和并排复核页。输入说明与 SIEEB 复现实验见 [设计比选指南](../../src/tuligo/references/design.md)。

```powershell
tuligo guide design
tuligo design study.json comparison --render --json
```

## 从一句话确定交付要求

直接说你想做什么。Tuligo 在当前对话里每次只问一个影响结果的问题。比如“做个圆明园大水法”会先澄清要展示现存遗址还是历史原貌。你说“给游客介绍，能绕到背面看”，就同时确定了用途和观看方式。其余问题根据你的回答继续，已经说清的内容无需重选。

当用途、观看方式、建模标准、画面风格和交付偏好都已明确，助手会在后台记录选择并开始制作。下面的命令供开发和复核使用。

```powershell
tuligo intent "按图复原椅子用于展示，近看扶手弧度，白模，质量优先" --use display --view near --level L4 --style clay --priority quality --focus 扶手弧度 --output intent.json
tuligo guide intent
```

实物复原时在 plan.json 引用 intent.json，并用 features 将重点绑定到具体规则与局部对照。未核实的特征会阻止细化验收。快速小样不改变几何要求。关键词建议由智能体结合原话和参考图核对。普通建模、独立渲染和旧计划仍可单独使用。详见[需求与验收说明](../../src/tuligo/references/intent.md)。

## 影视级建模

选择 `--level FILM` 时，助手先整理已有资料，通过宿主生图工具补齐同一设计的多个视角，再按图建模并检查特写和环绕效果。CLI 在本地整理镜头清单、记录图像来源并核对模型。`--style cinema` 可独立选择电影感画面。历史项目可单独保留 L4 复原版。参考 [影视级建模指南](../../src/tuligo/references/film.md) 或运行 `tuligo guide film`。

## 按实物或图纸复原

使用 `tuligo guide fidelity` 查看[参考取证、几何纠偏和分级验收](../../src/tuligo/references/fidelity.md)。可在多个固定机位下同时检查整体轮廓、局部剖面、应有的构件、填充区域和预留开口。输入 Tuligo 构件配方时可在给定范围内自动调整几何参数。任意生成器输出的静态 GLB 都可用 `--scene` 接入核验。

```powershell
tuligo reconstruct --example > plan.json
# 用实际参考目录、机位、构件、局部区域和独立尺寸替换示例
tuligo reconstruct plan.json --check --target final --json
tuligo reconstruct plan.json rev1 --recipe assembly.json --target final --json
# 看完每个视图和局部后，在 observations.json 副本中逐项记录结论
tuligo accept rev1 observations.json decision.json --json
```

没有依据时先补资料。几何未达标时查看返工项并建新版本。终审前 `--target final` 返回 2 为正常待审状态。只有对应版本的验收报告中 `stage` 为 `final` 表示声明范围内通过终审。单独使用 model、preview、trace、inspect、validate 的方式保持不变。

## 通用建模、光追和实景复核

已有静态 GLB 可直接用 `tuligo trace model.glb view --preset studio --json` 自动取景光追。快速正交草图用 preview。新建模型可以用 JSON 构件、Python 或其他建模器。完整示例见 [通用复原指南](../../src/tuligo/references/reconstruction.md)，也可运行 `tuligo guide reconstruction`。

```powershell
tuligo model --example > assembly.json
tuligo model assembly.json assembly.glb --json
tuligo scan assembly.glb --report findings.json --json
tuligo trace assembly.glb view --width 1600 --spp 64 --json
```

根据实物复原时，先用 reference 提取并核对参考轮廓。inspect 会在测量报告里区分几何实测、仅计数或身份检查、未测构件。可声明 coverage 要求和 ring、radial 规则。scan 的交叠等提示需要结合设计判断。用 compare --render 并排查看参考图、模型和投影差异，critique 记录五项审阅结论，下一轮 compare --previous 固定机位。命令各自独立，实景相似度需实际看图核实。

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

Tuligo 是在本地运行的工程建模、核验与渲染工具。终端、Skill 和未来的桌面应用都可以启动同一个 `tuligo` 进程。构建、出图和校验无需启动 Codex、Qoder 或 Blender。

## 选择起点

已有模型时直接使用 `tuligo inspect part.glb --json` 清点，也可显式提供任意工程的验收条件。已有参数方案时可用 `tuligo check dimensions.json --json`。只在需要辅助选择可行范围时追加 `--assist`。两种方式均保留原始方案。按编号查看历史报告用 `tuligo report audit.json --rule ID --json`。

[通用规则、单位、示例和适用范围](../../src/tuligo/references/general.md) 也可用 `tuligo guide general` 查看。下文矩形柱廊流程仅适用于相应建筑形制。

## 安装与插件

在源码目录运行。Python 3.11 或更新版即可执行基础建模和尺寸核对。安装可选读取工具时用 `python -m pip install -e ".[intake]"`。首次构建原生程序前，参见[运行环境](../../examples/README.md#native-runtime)。

```powershell
tuligo --version
tuligo doctor --json
tuligo guide
tuligo assets 乔木 --limit 3 --verify --json
```

Codex 使用本仓库提供的 [Tuligo 技能](../../plugins/tuligo/skills/tuligo/SKILL.md) 调用同一命令行。PowerShell 中进入仓库根目录后执行以下命令。

```powershell
python -m pip install -e .
codex plugin marketplace add (Get-Location).Path
codex plugin add tuligo@tuligo-local
```

在新会话中选择插件。外部模型评审需要明确授权，插件本身不会安装 Rust、驱动或其他专业工具。

源码检出的光追程序默认用工程的 `build/native`，独立安装沿用用户目录中的 `.cache/aec-studio/target`。设置 `CARGO_TARGET_DIR` 可以覆盖默认位置。build 和 photo 使用离线构建。新机器需先准备好 Rust 依赖。在允许下载依赖的环境中可执行以下命令。无需从旧 Skill 复制任何代码。

```powershell
$manifest = python -c "from tuligo.api import ROOT; print(ROOT / 'engine/runtime/Cargo.toml')"
cargo fetch --locked --manifest-path $manifest
```

已烘焙资产可直接使用。新增 MaterialCraft 配方、转换 DWG 或外部评审各有附加工具，按需查阅相应指南。资产的再分发条件按各目录来源记录核对。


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

## 按目标调用

| 任务 | 入口 | 输入与输出 |
| --- | --- | --- |
| 从证据建模 | `tuligo build P --revision v1 --mode model --json` | 矩形外围柱廊模板。读取 brief.json 与所引用的文件，交付 Sculta、GLB、查看页、核验和 ZIP |
| 直接出两张图 | `tuligo build P --revision v2 --mode full --profile park --json` | 只在适合的柱廊花园使用 park。光追前设好材质、植被、铺装和灯光，省掉默认效果图 |
| 既有建筑调图 | `tuligo photo P/base P/new --levels 4,3,3,4 --full --json` | 基准要用已经出过双机位的默认版本，含 Plant.glb 和两个视角目录。只有模型的目录无法使用。省略 --full 做小样 |
| 核对 photo 成图 | `tuligo verify P/base P/new --json` | 读取完整基准与出图目录，复核相机、图像、输入、参数、工程记录 |
| 污水厂等通用场景 | `tuligo render P --series test --audit --full-recompute --rounds 1 --json` | 场景工作副本需有 Plant.glb 或配置好的 Sculta 源、shot.json、art.json。启用核验还需 checks.json 与 contract.lock.json |
| 静态 GLB 实测 | `tuligo inspect scene.glb checks.json report.json --json` | 读取实际几何，报告写入新文件 |
| 只复核工程 | `tuligo render P --series check --audit-only --json` | 无需渲染。用 --sources 指向锁定的依据目录 |
| 原始资料与工程复验 | `tuligo guide replay` | intake、cad、math、layout、controls、audit |
| 变体和交付复用 | `tuligo guide render` | --variants、--reuse-scene、--rescore-from、--reuse-from 等只在合适的场景启用 |
| 可选的外部评审 | `tuligo guide visual-loop` | review、refine 和 trial 仅在明确授权后使用 --authorize-reviews，常规建模出图不发送画面 |

表中的 P、版本、文件名是示例。新修订和成图目录应使用未占用的名称。一般工程要先建立来源、参数与构件的对应关系。当前 build 未覆盖任意建筑或从施工图自动生成整座污水处理厂。成品查看页和 ZIP 用于交付，后续增量工作请保留完整工作目录。正式工程审查与视觉验收仍需单独完成。

## 供桌面软件使用

- 推荐每个任务启动一个 CLI 进程。用参数数组传路径，避免拼接 shell 字符串。每个任务有独立的输出目录。GPU 任务按资源排队。
- 传入 `--json` 后，标准输出是一条 UTF-8 JSON。读取 `schema`、`version`、`command`、`ok`、`seconds`、`result` 或 `error`。原生程序诊断单独读取 stderr。退出码 0 表示命令执行成功，非零时查看 error 和诊断。2 也可表示检查需要人工复核。中断通常为 130。
- 对 build，使用 result.folder 解析工作文件，result.bundle 为空。审核完整模型并通过 deliver 后才能交付。对 photo 和 verify，读取 result.report 进一步查看原始指标。render 的 results 按系列列出报告和候选文件。辅助命令保留原工具的文本或 JSON 结果。
- `seconds` 从命令分发起计时。需要用户实际等待时间时在宿主计时，涵盖进程启动和退出。ok 不表示视觉质量已通过人工审查。
- `src/tuligo/api.py` 提供核心调用函数，`cli.py` 负责命令和返回协议，`engine/` 含工程逻辑与渲染后端。Python 内嵌调用应串行使用，网格构建器使用进程内状态。Skill 位于 `skill/aec-studio`，仅有调用说明、界面配置和为 4.x rebuild.ps1 保留的命令转发器。
- 旧版缓存记录绑定引擎路径与代码指纹。升级后缓存可能失效，要求一致性时保留基准文件并重新核验。不会把缓存命中计作新渲染。

## 开发验证

```powershell
python -B -m unittest discover -s tests
python -m pip wheel --no-deps --no-build-isolation -w dist .
```

第二条要求本地已有 setuptools 77 或更新版。使用内含 bdist_wheel 的版本，或预装 wheel。测试覆盖几何、交付、复用、双评审记录以及 CLI 协议。光追与机器环境另做实测。
