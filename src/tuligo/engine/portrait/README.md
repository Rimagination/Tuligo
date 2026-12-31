# Tuligo 轻量人像工具

面向沈砚静态头肩基模的独立 Rust 命令行工具。一次拟合产生约 1.5 KB 的形状参数。日常套用参数只需要原始 GLB、参数 JSON 和默认构建的程序。原模型的眼球、发型、材质、服装与 UV 保持可复用。

## 本机复现

在 Tuligo 项目根目录使用 PowerShell。已编译程序和本次渲染保存在 `output/yan-gnm`。从输出目录运行时可用 `$out = (Get-Location).Path`。

```powershell
$out = (Resolve-Path ./output/yan-gnm).Path
$base = "$out/base.glb"
& "$out/tuligo-portrait.exe" lite $base "$out/shape.json" "$out/test.glb"
& "$out/tuligo-portrait.exe" lite $base "$out/broad.json" "$out/test-broad.glb" 0.85
```

- `apply` 保持原始索引与三角面数，`lite` 额外精简散发曲线并为适合的图元写入 16 位索引。强度范围为 0 至 1.25，默认 1。0 保留原始脸型。
- `shape.json` 是两张图得到的统一脸型。偏方的 `broad.json` 和偏窄的 `slim.json` 沿统计形状空间里的下脸宽高变化方向生成。三者都是同一角色。
- 每次从未精简的 `base.glb` 开始，软件针对原始的沈砚基模标定。它仅处理特定名称、无交错浮点顶点、32 位索引和独立属性缓冲的静态 GLB。套用程序不生成新皮肤、头发、眼球或骨骼。
- `view.html` 的实时视窗显示双图拟合版，其余脸型通过同机位静帧比较。预览页依赖同一目录下的 PNG。使用 `src/tuligo/engine/portrait/make-view.ps1 -OutputDir $out` 可从本次渲染和 GLB 重建预览页。

## 可选的一次性拟合

```powershell
$cal = "$out/calibration"
$yan = Join-Path $HOME 'Tuligo/xianxia/Yan'
& "$cal/fit.exe" fit $cal "$yan/AI-Yan.png" "$out/new-fit"
& "$out/tuligo-portrait.exe" lite $base "$out/new-fit/shape.json" "$out/new-face.glb"
& "$cal/fit.exe" fit $cal $yan "$out/new-pair"
```

单图输入为居中近正面、面部占主要画面的 PNG 或 JPEG，使用中心方形裁切。输入一个沈砚工程目录时，读取 `AI-Yan.png` 和 `reconstruction/skin.png`，并用同目录已有的 `measurements.npz` 及 `skin.npz` 取初始人脸框。无需 Python。只加载可信的本地校准目录，该目录含动态库。

Rust 通过 LiteRT 的 C 接口在 CPU 上运行 Google GLR 小模型。联合求解 64 个 GNM 身份系数和每幅图的弱透视相机。每七个点留出一个，使用其余点的预测方差和残差加权。导出的 `gnm.obj` 是以毫米为单位的中性几何。将其中 68 个锚点映射到沈砚网格时限制深度位移，保护眼眶，以变形场的逆转置修正法线。原始拟合网格和带材质的 GLB 具有不同拓扑。

`fit.json` 的误差是 448 像素裁切图上，平均头形完成相机对齐后和完成身份拟合后的留出点误差中位数。它衡量原始 GNM 拟合，不能代表最终 GLB 的三维精度或审美质量。两幅参考来自 AI 生成，不能当作独立实拍视角。

## 构建与数据

```powershell
Set-Location src/tuligo/engine/portrait
cargo test --locked --release --all-features
cargo build --locked --release --features fit
# 需要同时保留两个程序时，先另存带 fit 的可执行文件。
cargo build --locked --release
```

本例使用 Windows x64、Rust 1.95.0、Tuligo Native 0.2.1。默认构建只依赖 glam 和 serde_json。校准目录内的文件来自下列项目。

- [Google GNM v4](https://huggingface.co/google/gnm-v4/tree/main/v4_0) 的 `gnm_head.npz`，保存为 `head.npz`。
- [Google GLR v4 small](https://huggingface.co/google/glr-v4/tree/main/v4_0/tflite/glr_head_small) 的 `model.tflite` 和 `metadata.json`，保存为 `glr.tflite`、`glr.json`。
- [GNM 的 68 点定义](https://github.com/google/GNM/blob/aa3c1150a8b0ab75304cd8784a840accb5a47f0c/gnm/shape/data/landmarks/head_sparse_68.txt) 与项目 LICENSE。
- [LiteRT 2.5.1](https://pypi.org/project/ai-edge-litert/2.5.1/) Windows x64 发行包中的 `libLiteRt.dll`。

`performance.json` 记录默认程序一次预热和七次计时，包含模型读入、变形、散发精简与写盘，不含初次拟合和光追出图。三维预览沿用旧版角色资产。本次没有运行 TOPOS、SOAP 或 HairDeck 的生成模型。
