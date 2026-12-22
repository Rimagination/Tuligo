# 花盆和沙发实测 · Tuligo vs Blender

[中文首页](../../README.md) · [English home](../../README.en.md) · [Raw timings and quality checks](results.json) · [Runnable recipes](../../examples/README.md)

2026-12-22 · Windows · RTX 4070 Laptop 8 GB · driver 591.59 · Tuligo `0.1.0-dev.23` · Rust Release + Vulkan · OIDN 2.3.3 CUDA · Blender 4.5.16 LTS Cycles + OptiX

这是[首发前内部迭代](../history.md)的实测，原始记录中的 `release` 保留当时的构建标识。公开版 `0.1.0` 没有重新计时。

These measurements come from [internal build 23](../history.md). The raw `release` field retains the original build ID. The public version `0.1.0` has not been timed separately.

## 计时结果 · Median seconds

| 任务 / Task | Blender | Tuligo | Blender ÷ Tuligo |
| --- | ---: | ---: | ---: |
| 花盆 / Planter, recipe to GLB | 1.499 | 0.607 | 2.47× |
| 沙发 / Sofa, recipe to GLB | 3.955 | 0.621 | 6.37× |
| 花盆 / Planter, 2560 × 2240 | 13.743 | 7.969 | 1.72× |
| 沙发 / Sofa, 2560 × 1760 | 12.356 | 6.297 | 1.96× |
| 花盆特写 / Planter detail, 1920 × 1280 | 6.052 | 3.557 | 1.70× |
| 沙发特写 / Sofa detail, 1920 × 1280 | 7.847 | 3.863 | 2.03× |

### 读数说明

- 建模从相同的确定配方开始，计入设备初始化、网格、贴图、材质绑定和 GLB 写盘。预热后，Blender 跑 3 次、Tuligo GPU 跑 7 次。Blender 用 NumPy 和 bpy 创建几何，通过独立进程调用同一套 Vulkan 贴图生成器。扣除该进程额外启动与文件传输开销后，估计倍率约为 **2.19×、6.09×**。
- 渲染从读入同一 GLB 到一张 16 位 PNG 写盘，每镜头各跑 3 次，包含建场和降噪。主图采样上限 768，特写 512。双方自适应阈值均为 0.035，估计方法不同。排除顶层应用启动、设计、审片和验收打包。各阶段独立计时。
- 两件 Tuligo 模型和主图在这次测试中通过 FILM 与 Q4 审阅。特写用于比较。两套渲染器的色调、反射和细节保留有差别。此处没有盲评，结果仅代表这两个场景。首页是按配方重渲的小尺寸预览。
- 脚本复跑需要原始参考图、已审阅的工程、机位及其他本地证据。本仓库只提供公开配方、运行脚本、实测摘要及去掉本机路径的决策记录。新运行需要单独复核。

### How to interpret the numbers

- Both tools start from the same authored recipe and build a fresh model. Timings include device setup, geometry, textures, binding and GLB export. After warm-up we measured three Blender builds and seven Tuligo GPU builds. Blender creates its geometry with NumPy and bpy and calls the same Vulkan texture baker as a separate process. Removing the helper's estimated launch and transfer overhead gives **2.19× and 6.09×**.
- For each view, three fresh renders start with the same GLB and finish with one denoised 16-bit PNG. Sampling caps are 768 for the main view and 512 for details. Both use a 0.035 adaptive threshold with different estimators. Application startup, design, review and packaging are excluded. Do not multiply the two ratios.
- Both Tuligo models and main images passed the project's FILM and Q4 checks for this run. Close-ups are supplementary. The engines differ in color management, reflections and denoising. This was a two-scene comparison without a blind equivalence study. The home page uses smaller renders of the same recipes.
- The public examples run independently. Repeating the historical benchmark also requires the original reviewed projects, references and shot evidence, which are excluded from this checkout. Local package paths have been removed from the decision records. A new run requires a new review.

## 图像与记录 · Visual evidence

从左到右为 Tuligo 原版、加速版、Blender。特写上排为降噪前，下排为成图。

Left to right, original Tuligo, accelerated Tuligo and Blender. Detail sheets show the raw crop above the finished crop.

### 花盆 · Planter

![Planter comparison](planter-hero-views.png)

[釉面特写 / Glaze](planter-macro-detail.png) · [终审 / Decision](planter-decision.json) · [审片 / Review](planter-review.json)

### 沙发 · Sofa

![Sofa comparison](sofa-hero-views.png)

[织纹与缝线 / Fabric and stitching](sofa-macro-detail.png) · [终审 / Decision](sofa-decision.json) · [审片 / Review](sofa-review.json)

[Developer protocol](../../experiments/film_compare/README.md) · [Build timings](../../experiments/film_compare/build_trials.py) · [Blender exporter](../../experiments/film_compare/full_model.py) · [Render timings](../../experiments/film_compare/full_stills.py) · [Image checks](../../experiments/film_compare/audit_stills.py)
