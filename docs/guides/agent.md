# 接入 AI Agent · AI Agent setup

[简体中文](../../README.md#快速开始) · [English](../../README.en.md#quick-start)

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
