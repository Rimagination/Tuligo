# 接入 AI Agent · AI Agent setup

[简体中文](../../README.md#快速开始) · [English](../../README.en.md#quick-start)

## 1. 安装 Tuligo · Install Tuligo

用 Python 3.11+ 在仓库根目录运行。已安装的用户只需核对版本。

Run from the repository root with Python 3.11+. If already installed, check the version.

```sh
python -m pip install -e .
tuligo --version
```

## 2. 连接客户端 · Connect your client

**Codex**　已安装客户端的用户可在仓库根目录运行以下 PowerShell 命令，然后在新会话中选择 Tuligo。

With the client installed, run these commands in PowerShell from the repository root. Select Tuligo in a new session.

```powershell
codex plugin marketplace add (Get-Location).Path
codex plugin add tuligo@tuligo-local
```

**Qoder**　插件目录为 [plugins/tuligo](../../plugins/tuligo)，其中包含 [Qoder 清单](../../plugins/tuligo/.qoder-plugin/plugin.json) 和 [技能说明](../../plugins/tuligo/skills/tuligo/SKILL.md)。按客户端支持的方式加载本地插件。

Load [plugins/tuligo](../../plugins/tuligo) using the client's local plugin support. The directory includes the Qoder manifest and shared skill.

## 3. 验证连接 · Check the connection

> 用 Tuligo 运行 `tuligo --version`，然后列出可用的建模工具。先不要渲染。

> Run `tuligo --version` and list the available modeling tools. Skip rendering for now.

返回的版本号应与终端一致。渲染还需[原生引擎和显卡支持](../../examples/README.md#native-runtime)。外部模型可能收费，发送项目资料前请确认授权。

The version should match your terminal. Rendering also needs the [native tools and a compatible GPU](../../examples/README.md#native-runtime). External models may incur charges. Get permission before sending any project files.
