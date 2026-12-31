# 接入 AI Agent · AI Agent setup

[简体中文](../../README.md#快速开始) · [English](../../README.en.md#quick-start)

## 从任务开始 · Task discovery

当前源码构建提供 `guide`。优先使用已指定的程序。在本仓库开发时，固定使用当前构建路径，避免 PATH 中的旧程序接手后续命令。旧版不认识 `guide` 时，用 `doctor --json` 确认实际支持的命令。

```powershell
$tool = ".\dist\native\tuligo-native.exe"
& $tool guide --json
& $tool guide city --json
& $tool inspect model.glb --brief
```

已知任务可直接查第二条。要创建物件用 `guide model`，只改部件用 `guide edit`，调整材质用 `guide bake`，只出图用 `guide trace`。做城市模型用 `guide geo`，选 `argv` 输出 GLB 或选 `tiles_argv` 输出 Cesium 瓦片。需要建模并实渲时选 `guide city`。这些查询只返回说明。

**查询名可以比实际命令更具体。** 例如 `guide human` 的 `argv` 从 `model` 开始。只按返回的命令调用。查基础命令时，`related` 列出其余可选主题。没有 `argv` 且包含 `external` 的条目描述独立工具，先核实本机是否有对应程序和输入资产。标为 `source_example` 或 `source_docs` 的路径相对源码仓库根目录。

| 用户想做什么 | 直接查询 | 优先检查 |
| --- | --- | --- |
| 建成年人体、调指关节或检查步态 | `human`、`fingers`、`gait` | 静态配方和绑定工程分开。看 `rigged`、`pose` 和 `sole_check` |
| 从原始基模调脸型，或从曲面制作头肩像 | `portrait` | 单独核对沈砚基模与形状参数，原创露弥示例无需该基模 |
| 做一棵树、融合曲面、开门窗洞口 | `tree`、`fusion`、`openings` | 米制尺寸、融合网格间距、洞口是否需要留空 |
| 连续改件或核对穿插和悬空 | `session`、`assembly` | `stdin` 每行一个操作。先确认部件名和版本。装配看 `review_required`、`assembly` 及完整报告 |
| 试材质、看五种展示图、用多个机位 | `materials`、`modes`、`views` | 同一布景多机位用 `studio` 的 `views`，不同静态工程用 `batch` |
| 留线性底片、只改曝光、检查慢帧 | `exr`、`develop`、`diagnose` | 已有渲染记录先离线诊断。缺少性能数据再查 `profile` |
| 拟合参考图、跟拍纸张、编排多镜头 | `fit`、`paper`、`film` | 遮罩和相机要匹配。完整视频前先核对关键帧和计划 |

AI 读取 `result` 中的参数数组 `argv`，第一个元素是命令名。把示例值换成用户的输入和新输出位置。用同一个程序按数组传参。若有 `input`，可把这个字段单独写成对应的 JSON 文件。若有 `example_argv`，可先输出工程样例，再只读需要修改的字段。已有工程不需要另建样例。

以最小 CPU 模型为例，以下命令在空工作目录中创建测试方块并核对尺寸。先把 `$tool` 设为程序绝对路径。以下写文件语法需要 PowerShell 7。

```powershell
$card = (& $tool guide model --json | ConvertFrom-Json).result
$card.input | ConvertTo-Json -Depth 16 | Out-File -FilePath model.json -Encoding utf8NoBOM -NoClobber
$buildArgs = $card.argv
$result = & $tool @buildArgs | ConvertFrom-Json
if (-not $result.ok) { throw $result.error }
$check = (& $tool guide inspect --json | ConvertFrom-Json).result
$check.rules | ConvertTo-Json -Depth 16 | Out-File -FilePath rules.json -Encoding utf8NoBOM -NoClobber
$checkArgs = $check.check_argv
& $tool @checkArgs
```

`--brief` 已包含 JSON 输出。优先看 `ok`、`exit_code`、产物路径及核验状态。需要全量细节时按 `result.report` 读取已落盘的报告。用 `--json` 代替 `--brief` 可请求完整返回。退出码 2 表示核验未通过或需复查。缺少规则时 `geometry_passed` 为 null。失败时保留原始错误文本，`hint.action` 供分类，`hint.guide_argv` 用于查询对应命令。

**MCP**　先用 `tuligo_guide` 传 `{}` 查询任务，或传 `{"topic":"model"}` 直接获取模板，再把 `structuredContent.input` 作为 `tuligo_model` 的 `model` 参数。返回的 CLI 参数仅供本机调用。MCP 不执行这些参数。

**English** · On current source builds, run `guide TASK --json` directly or call `tuligo_guide` with an optional `topic`. Use `result.input` for the sample data and pass `result.argv` as separate arguments to the same executable. A task like `human` can use `model` as the actual command. Follow `related` when needed. An `external` entry describes a separate tool with its own prerequisites. Replace sample paths and use new outputs. Request compact JSON with `--brief`. Check the exit code, review status and report path before reading a full report.

## 先看工作量 · CPU preflight

`guide TASK --json` 的 `preflight_flag` 表示该任务支持预检。首次跑大场景、批量项目或动画前可以保留全部参数，追加 `--check`。例如下列命令只写第一行指定的示例文件。

```powershell
& $tool example scene.json
& $tool studio scene.json study --study --width 256 --spp 2 --check --brief
```

成功时 `checked_only: true`。示例从 48 帧里挑 12 帧，在 256 × 192、每像素 2 次采样下合计 1,179,648 次。各机位独立计数，线框的光追采样数为零。`pixel_samples` 表示请求量，实际耗时还受硬件、材质、缓存和自适应采样影响。要执行时去掉 `--check`，复用同一输出位置。输入来自标准输入时要重传。

| 命令 | CPU 预检范围 |
| --- | --- |
| `model`、`rig` | 内存建模、测量，或姿态及配置的接触核验 |
| `geo`、`city` | 读取地图、高程和引用的街道资源，检查分块计划。城市出图还检查机位和部分渲染设置。不会生成城市网格 |
| `studio`、`trace`、`animate`、`batch` | 场景、指定规则、机位或动画、计划采样量。批处理遇到阻塞会返回项目位置 |

预检不启动 GPU，不创建文件或目录，也不会验证实际写入权限、后期材质绑定、编码器或成片效果。组合 `--bake` 时不支持预检。多镜头剪辑沿用 `film --plan`。

仅在指定 `rules.assembly` 时做装配检查。尺寸不符或需复查时，渲染在该场景出图前停下，退出码为 2。检查 `issues`、`assembly`、`sole_check` 或嵌套的 `inspection`，按 `hint.guide_argv` 查询。吊装等有意悬空的模型需按设计判断。MCP 的 `tuligo_model` 和 `tuligo_rig` 可传布尔值 `"brief": true`。核验未通过或需复查时，读取 `isError: true` 附带的 `structuredContent`。

**English** · When a guide includes `preflight_flag`, append `--check --brief` to the same CLI arguments. A CPU preflight writes no output. Remove `--check` to run. Sample counts describe requested work. GPU availability, final material binding, encoding and file writes remain untested. Explicit assembly reviews now block rendering. On exit 2 or MCP `isError: true`, inspect the findings before continuing. The model and rig tools accept `brief: true`.

## 1. 安装 Tuligo · Install Tuligo

**Rust 原生预览版**　从 [Releases](https://github.com/Rimagination/Tuligo/releases) 下载 Windows x64 便携包，解压后将 `tuligo-native.exe` 所在目录加入客户端的 PATH，或告诉助手完整路径。也可按[原生指南](native.md)从源码构建。运行 `tuligo-native doctor --json` 了解本机命令。生成模型、检查尺寸和预览造型可直接使用 `model`、`inspect` 和 `preview`。[台灯示例](../../README.md#快速开始)只用 CPU。

**MCP**　支持 stdio 的客户端可将命令设为 `tuligo-native` 的实际路径，参数为 `["mcp"]`。用内联数据检查模型、动作和时间轴。试拍和写文件使用本地 CLI。`example --json`、`example --film --json` 和 `example --paper --json` 分别提供单场景、多镜头和风场样例。

**角色与参考图**　`example --walk --json` 提供可编辑的行走工程。`tuligo_gait` 和 `tuligo_rig` 在内存中检查[步态](native-gait.md)与[绑定](native-rig.md)。`fit PLAN.json 新目录 --json` 用本地图片完成[静态轮廓拟合](native-fit.md)。

**Rust preview** · Extract the Windows x64 archive from [Releases](https://github.com/Rimagination/Tuligo/releases) and add the directory containing `tuligo-native.exe` to your client's PATH, or use the full executable path. Run `tuligo-native doctor --json` to check capabilities. For MCP over stdio, use that executable with `["mcp"]` as its arguments. The standalone CLI and MCP server work without Python.

### 可选的 Python SDK · Optional Python SDK

用 Python 3.11+ 在仓库根目录运行。已安装的用户只需核对版本。

Run from the repository root with Python 3.11+. If already installed, check the version.

```sh
python -m pip install -e .
tuligo --version
```

<a id="auto-update"></a>

## 通用技能与自动更新 · Portable skill and automatic updates

支持 [Agent Skills](https://agentskills.io/specification) 本地目录的客户端可以共用同一份 `SKILL.md`。从 [GitHub 正式版](https://github.com/Rimagination/Tuligo/releases/latest) 下载 [tuligo-update.py](https://github.com/Rimagination/Tuligo/releases/latest/download/tuligo-update.py)，按同页的 `SHA256SUMS.txt` 核对文件。更新器只依赖 Python 3.11+ 标准库。以下命令按需选一条。

| 操作 | 命令 |
| --- | --- |
| 立即安装并启用每日更新 | `python tuligo-update.py enable` |
| 只查版本 | `python tuligo-update.py check` |
| 只安装或同步一次 | `python tuligo-update.py sync` |
| 停止每日更新，保留已安装文件 | `python tuligo-update.py disable` |

默认目录为 `~/.agents/skills/tuligo`。如果客户端不扫描这里，让它加载该目录或加 `--target` 指定一个新的目录，路径包含末尾的 `tuligo`。多个客户端共享一个目录时只需启用一次。独立目录逐一启用。以下为替代用法。

```sh
python tuligo-update.py enable --target "~/.local/share/my-agent/skills/tuligo"
python tuligo-update.py enable --kind codex --target "~/.local/share/my-codex-plugins/tuligo"
python tuligo-update.py enable --kind qoder --target "~/.local/share/my-qoder-plugins/tuligo"
```

各命令复用相同的 `--kind` 和 `--target`。首次迁移选择新目录，切换客户端的加载路径，避免同时加载两份。已有商店安装的缓存请交给客户端管理。客户端若不支持加载本地目录，仍需走其安装流程。更新后按客户端要求刷新或新开会话。没有 Python 时可手动解压 `tuligo-skill-VERSION.zip` 到技能目录。

**工作方式**　`enable` 先同步一次，随后把本地更新脚本复制到 `~/.tuligo/updaters/`。Windows 使用当前用户的任务计划程序，Linux 和 macOS 使用用户 crontab，计划于本机时间每天 12:30 执行。机器当时需运行且允许该用户执行计划任务。如果调度不可用，检查返回的 `error`，也可用现有调度器定期运行 `sync`。手动同步不会创建定时任务。

**更新范围**　只获取 Tuligo 正式版的校验清单及所选小包，按具体版本下载并检查 SHA-256。校验依赖同一 GitHub 仓库的发布权限。不会上传项目、降级或自动执行下载包里的脚本。断网、文件校验失败、目标已有未托管内容或本地修改时停止替换。要保留定制版本，可先停用更新，再为官方版指定新路径。引擎、SDK 和更新器本身仍由用户升级。

**English** · Run `python tuligo-update.py enable` once to opt in, or `sync` for a one-time install. The default is `~/.agents/skills/tuligo`. Use `--target` for a different, initially empty folder. Use the same options with `check` or `disable`. Point each compatible host at the managed folder and reload if needed. Scheduled checks run at 12:30 local time via Windows Task Scheduler or user cron. An offline machine can miss a run. Local edits and unmanaged folders are preserved. Engine, SDK and updater upgrades are separate.

## 2. 连接客户端 · Connect your client

告诉助手要做什么、交付什么、哪些参数要保持不变。例如「把灯罩抬高 5 毫米，保留底座，给我新模型和尺寸报告」。助手负责写 JSON。只有需要视频时，才把动作、摄影和声音排进[节奏表](../../src/tuligo/references/storyboard.md)。

使用 Python SDK 时可运行 `tuligo direct --json`，读取 result.example_argv 和 result.next_argv，保持参数分离。使用 `tuligo direct --intent intent.json --json` 获取待补项或机位计划。完整示例见[创作指引](../../src/tuligo/references/direct.md)。

**Codex**　已安装客户端的用户可在仓库根目录运行以下 PowerShell 命令，然后在新会话中选择 Tuligo。

With the client installed, run these commands in PowerShell from the repository root. Select Tuligo in a new session.

```powershell
codex plugin marketplace add (Get-Location).Path
codex plugin add tuligo@tuligo-local
```

**Qoder**　插件目录为 [plugins/tuligo](../../plugins/tuligo)，其中包含 [Qoder 清单](../../plugins/tuligo/.qoder-plugin/plugin.json) 和 [技能说明](../../plugins/tuligo/skills/tuligo/SKILL.md)。按客户端支持的方式加载本地插件。

Load [plugins/tuligo](../../plugins/tuligo) using the client's local plugin support. The directory includes the Qoder manifest and shared skill.

## 3. 验证连接 · Check the connection

> 运行 `tuligo-native doctor --json`，告诉我版本号和可以在 CPU 上完成的任务。先不要渲染。

> Run `tuligo-native doctor --json` and list the version and supported CPU operations. Skip rendering for now.

返回的版本号应与终端一致。仅安装 SDK 时用 `tuligo --version`。光追还需[原生引擎和显卡支持](../../examples/README.md#native-runtime)。外部模型可能收费，发送项目资料前请确认授权。

The version should match your terminal. For an SDK-only setup, use `tuligo --version`. Ray tracing also needs the [native tools and a compatible GPU](../../examples/README.md#native-runtime). External models may incur charges. Get permission before sending any project files.
