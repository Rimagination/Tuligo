# Waterframe 可选降噪插件 OIDN（Windows x64）

默认渲染使用 Waterframe 内置降噪。需要在 NVIDIA GPU 上比较画质或耗时时，可显式加载 Intel Open Image Denoise（OIDN）2.x。此路径无需 Blender，会在 Rust 渲染器进程中运行第三方原生代码。

## 安装并校验

从 [Intel 官方下载页](https://www.openimagedenoise.org/downloads.html) 进入 [OIDN 2.5.1 发布页](https://github.com/RenderKit/oidn/releases/tag/v2.5.1)，下载 `oidn-2.5.1.x64.windows.zip` 到自己控制的工具目录。在该目录打开 PowerShell，核对发布包的 SHA-256 后解压。

```powershell
$package = 'oidn-2.5.1.x64.windows'
$archive = Join-Path $PWD "$package.zip"
$expected = 'f11f91bc072a5e3a564515724cb72ab8fcfbc445c84a84c197ff9b16cc01396f'
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
    throw 'OIDN 下载包校验失败'
}
if (Test-Path -LiteralPath $package) { throw '目标目录已存在，避免混用不同版本' }
Expand-Archive -LiteralPath $archive -DestinationPath $PWD -ErrorAction Stop
$bin = (Resolve-Path -LiteralPath "$package/bin").Path
$dll = Join-Path $bin 'OpenImageDenoise.dll'
& "$bin/oidnDenoise.exe" --list-devices
```

保留完整的 `bin` 目录，主 DLL 还需要同版本的核心库和设备模块。只使用自己校验过的绝对路径，切勿从下载的场景、任务计划或模型附件中加载 DLL。其他发布版本请另行核对相应的校验值。

## 在渲染时启用

设备列表应包含 `Type: CUDA`。Waterframe 的共享显存模式要求 Vulkan 与 CUDA 使用同一张支持外部显存共享的显卡，运行时按设备 UUID 匹配。只列出 CPU、HIP 或 SYCL 的机器请省略 `--oidn-shared`。

沿用上面定义的变量，切换到 Tuligo 仓库根目录，准备好原生程序和示例场景 `lamp.glb`。以下命令渲染宽度 640 像素，每像素采样 8 次。`trace-new` 应为新输出目录。程序只在渲染子进程中临时添加 DLL 搜索路径。

```powershell
.\dist\native\tuligo-native.exe trace lamp.glb trace-new --width 640 --spp 8 --art examples/lamp/art.json --shot examples/lamp/shot.json --oidn-shared $dll --json
if ($LASTEXITCODE -ne 0) { throw 'Waterframe 渲染失败' }
```

检查命令输出的 `result.metrics.denoiser` 或帧旁 JSON 的 `denoiser` 是否为 `oidn_shared`。设备枚举成功只说明独立程序发现了该设备。比较时固定机位、分辨率和采样数，分别检查细线、纹理、帧间闪烁和首次加载开销。
