# 花盆与沙发的 FILM 几何、Q4 静帧对照

[完整建模和成片实测](../../docs/benchmarks/README.md) 包含空场景建模、PBR、GLB 导出，另从读入模型计到一张 16 位 PNG。复现入口为 [reproduce_full.ps1](reproduce_full.ps1)。下方保留早期网格和双 PNG 口径，数值不可直接合并。

以下是开发者比较协议。完整测试需要保留本地验收工程及其来源，公开源码提供[可独立运行的模型配方](../../examples/README.md)。

这组实验回答两个问题。拿到已确定的配方后，各自需要多长时间才能得到可用网格？共用已验收的 GLB 时，各自需要多长时间完成主图和特写？

## 计时方法

- 由 native.py 对原始花盆 r2 和沙发 r5 执行 deliver 检查。校验两项的原始等级、版本、独立证据和交付资格。留在本机，不生成新的交付包。
- 两端都从 recipe.json 重新计算几何。Tuligo 取 Waterframe 的 geometry_s，包含带 UV、法线、切线和索引的原生网格。Blender 采用 NumPy 向量化计算、批量写入 bpy 网格、设置 UV 和分裂法线、更新场景。另列写入前的数组计算时间。Blender 计时区间内没有读取现成 GLB。每项先试跑一次，随后完整重建七次。两端都排除设计、材质制作、磁盘导出和程序启动。几何校验在计时结束后完成，按构件检查索引、世界坐标、UV 和法线。
- 渲染共用原始 GLB、相机、地面尺寸、四个柔光箱的角度、大小、辐射值和已烘焙的 PBR 贴图。Cycles 重建同一灯光分布，使用 OptiX 追光和降噪、AgX 色彩管理。Tuligo 使用 Vulkan、原有降噪与色彩处理。主图上限 768 spp，特写上限 512 spp。Tuligo 沿用原验收配置，主图固定采样，特写至少 128 spp、相对误差阈值 0.035。Cycles 使用自适应采样，阈值 0.035，最小样本数自动。两个引擎的误差估计方法有差异。
- 各镜头统计三个独立渲染的中位数。光追与降噪一栏使用可比的阶段计时。Waterframe 汇总读取场景、建场、追光回读、降噪时间。Cycles 取同步场景开始到 ViewLayer Finished 的日志时间，精度 0.01 秒。这里包含建场与降噪，不能单独代表光线求交性能。
- 双 PNG 一栏从渲染器开始执行计到降噪前、后两张 16 位 RGB PNG 都生成。使用同一输出盘。Waterframe 取 to_png_s，Cycles 取 render(write_still=True) 调用耗时。排除程序启动、准备相机与灯光、人工审图。Blender 已导入 GLB，Tuligo 需在此期间读取 GLB。停用持久场景和旧帧缓存。性能倍数均为 Blender 中位数除以 Tuligo 中位数。
- 质量检查使用同分辨率的主图、近景和原尺寸裁切。检查平坦区域残差、亮点比例、剪切比例，检查卷边、斑点、织纹、滚边、针脚以及明暗过渡。残差包含真实纹理，不能单独据此判断画质。两种色调和降噪保留各自的特点。Blender 样本用于计时比较，没有给它签发 Tuligo 产品交付许可。

## 本机复现

在 Tuligo 源码目录打开 PowerShell，先指定新的空输出目录。原始项目须保留完整证据和已注册的来源文件。渲染任务依次运行，避免争用同一显卡。

```powershell
$env:OFILM = "$env:LOCALAPPDATA/Tuligo/film-dev5"
$env:FBC = Join-Path $env:TEMP ('tuligo-benchmark-' + (Get-Date -Format yyyyMMdd-HHmmss))
New-Item -ItemType Directory -Path $env:FBC -ErrorAction Stop
$blender = (Get-Command blender -ErrorAction Stop).Source
$env:CUDA_MODULE_LOADING = "LAZY"
$env:PYTHONIOENCODING = "utf-8"
$env:PYTHONPATH = "$PWD/src"
python experiments/film_compare/native.py setup geom 0 1 2
& $blender -b --factory-startup --python-exit-code 1 -P experiments/film_compare/geometry.py -- geom_final 7
python experiments/film_compare/still.py direct
& $blender -b --factory-startup --python-exit-code 1 -P experiments/film_compare/cycles.py -- auto 3 sofa planter *> "$env:FBC/auto.log"
python experiments/film_compare/review.py auto planter sofa
python experiments/film_compare/results.py auto "$env:FBC/results.json"
```

每条命令均应成功。若 Cycles 日志包含内存、驱动或降噪错误，弃用该组数据。review.py 产生的内部对照图左边为 Tuligo，右边为 Blender，裁切上方为原始图、下方为降噪图。需人工核对，不会自动批准新作品。

## 开源模块对照

这组实验复用上文 `native.py setup 0` 建出的四个 Tuligo 场景，不需再运行 Cycles。保持 `$env:FBC`、`$env:PYTHONPATH` 和 `$blender` 的定义。以下命令在新目录输出各轮帧，需有可用的 CUDA、支持双精度的 Vulkan GPU、现有 Rust 离线依赖以及用于核对 16 位 PNG 的 OpenCV 与 NumPy。正式实验使用预编译的 SPIR-V。修改着色器时用运行时目录的 `compile-shaders.ps1` 和对应 Slang 版本重编。

```powershell
$lab = Join-Path $env:LOCALAPPDATA ("Tuligo/open-" + (Get-Date -Format yyyyMMdd-HHmmss))
$dll = Join-Path (Split-Path $blender) 'blender.shared/OpenImageDenoise.dll'
$exe = python -c "from tuligo.engine.forge import executable;print(executable()[0])"
$bench = 'experiments/film_compare/open_study.py'
$common = @('--exe', $exe, '--projects', $env:FBC)
python $bench oidn @common --out "$lab/oidn" --oidn $dll
python $bench reference @common --out "$lab/oidn"
$env:RAYON_NUM_THREADS = '4'
python $bench audit @common --out "$lab/checked"
python $bench edits @common --out "$lab/timed1"
python $bench hero @common --out "$lab/hero"
python $bench edits @common --out "$lab/timed2" --reverse
python $bench edits @common --out "$lab/timed3"
python experiments/film_compare/review_open.py $lab "$lab/oidn" "$lab/results.json"
```

每次成功后再执行下一条命令。`REFIT FAILED IMAGE PARITY` 会保留失败组数据，表示原位更新方案未通过成图一致性检查。正式入口只提供 `--gpu-edits`。首次部署可在同目录的原始 GLB 上运行以下命令，检查 `iterations.json` 中的 `verified`、`edit.gpu_vertices` 和 `edit.device_mesh_checked`。

```powershell
$scene = Join-Path $env:FBC 'planter/T-hero0'
'{"frames":[{"nodes":{}},{"nodes":{"Porcelain":{"scale":[1.012,1.0,1.006],"offset_m":[0,0,0.002]}}},{"nodes":{}}]}' | Set-Content -Encoding utf8NoBOM "$lab/planter.json"
tuligo iterate "$scene/Plant.glb" "$lab/planter.json" "$lab/verify-planter" --art "$scene/art.json" --gpu-edits --verify --width 256 --spp 16 --json
```
