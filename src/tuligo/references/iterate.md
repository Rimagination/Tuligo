# Rust 局部建模与增量渲染

固定拓扑编辑可同时启用 `--gpu-edits --sobol --adaptive-min 128 --oidn-shared TRUSTED_DLL`。要求 trace 采样上限至少为 128，低采样镜头请调整最小样本数。设备限制和参数含义见 `tuligo guide production`。用同批原始、编辑、撤销三帧配合 `--verify` 校验，对比 iterations.json 的哈希、timing.reuse.denoise、实际采样数与冷渲染记录。

`tuligo iterate` 处理一个静态三角网格 GLB 和一组修改，按顺序输出可单独使用的 GLB、16 位 RGB PNG、预览和计时文件。所有版本使用同一机位、分辨率和采样数。适合调整已有构件的位置、比例和光影。增加雕刻、修改拓扑或更换材质贴图要另建源模型或批次。命令使用离线 Cargo、Rust 和支持 Vulkan KHR 光追的显卡。

## 固定拓扑的 GPU 编辑实验

在已有的 `tuligo iterate` 命令后加 `--gpu-edits --verify`，先用一组平移、缩放和撤销操作核对模型和成图。第一帧建立场景，后续帧才有机会复用。冷启动和独立校验的时间需与连续修改分开看。

- `--gpu-edits` 把原始索引、位置和法线保留在显存。支持带内嵌 UV、法线和索引的单图元网格，要求世界变换是正轴向缩放和平移。没有双精度着色器、需要重新投影 UV、超出缓存或存在其他不支持的节点时，整次修改走 CPU。每帧计时里的 `edit.gpu_vertices` 给出实际写入数量。
- 公开入口继续重建受影响的光追加速结构。原位更新仅供底层实验使用，在完整分辨率上观察到像素变化。
- `--verify` 保留逐帧 GLB，检查实际 GPU 更新的顶点、法线和 UV，另起进程对照冷渲染。若结果不一致，批次校验失败。出片仍需按目标等级验收。

内部视频临时批次只取图像，省去重复导出的 GLB。公开的 `iterate` 默认保留所有模型。OIDN 对照实验与正式交付分离。

## 材质与显存复用

用 `tuligo forge` 建的模型应传入同目录的 `--art art.json`。已有模型使用其原始材质配置。下面的计划以原始配置为基准，调暗一组糖针、调整曝光，再恢复初始效果。

```json
{"frames":[
  {"nodes":{}},
  {"nodes":{},"pbr":{"Lemon":{"gain":0.32,"roughness_mul":0.84}}},
  {"nodes":{},"pbr":{"Lemon":{"gain":0.32,"roughness_mul":0.84}},"look":{"exposure":0.43}},
  {"nodes":{}}
]}
```

帧内 `pbr` 只可覆盖已绑定材质的 `gain`、`tint`、`roughness_mul`、`metallic_mul`、`normal_scale`。色调为三元组。覆盖值用于本帧画面，GLB 仍保留原贴图，复现画面时一并使用对应的 `-art.json`。

同一批次的设备、场景、光追管线、描述符和输出缓冲区驻留到进程结束。存在材质修改时，首帧会额外记录每个像素所有采样及反弹中的命中实例。后续材质因子变化只重算可能受影响的像素。实例编号碰撞只会扩大计算范围。几何或灯光变化会整帧重算。引导图、去噪、调色和编码保留整帧处理，纯后期可直接复用线性图。

查看计时文件的 `reuse` 字段。traced_pixels 和 reused_pixels 是追光像素数，不能当作时间加速比。记录依赖和额外目标图约需每像素 20 字节。超出预算时禁用局部追光。首帧和复用帧分别计时。使用 `--verify` 和 `--full-recompute` 检查同参数结果。

## 输入

命令示例使用大水法的节点名，换模型时先用 `tuligo inspect` 核实名称。文件由智能体在内部准备。修改只应用到当前版本列出的节点，下一版要保留前面的修改时必须再次列出。末尾空对象会恢复原模型。

```json
{
  "frames": [
    {"nodes": {}},
    {"nodes": {"Lion": {"scale": [1.12, 1, 1]}}},
    {"nodes": {"Lion": {"scale": [1.12, 1, 1]}, "Niche": {"offset_m": [0, 0, 0.02]}}},
    {"nodes": {}}
  ]
}
```

- 只接受活动场景中具有唯一名称的网格节点，允许平移、旋转和缩放分量组成的节点。带 matrix 的节点不能直接编辑。父节点修改会传递到子节点。拒绝蒙皮、动画和拓扑变化。
- 使用 Tuligo 的 Z 轴向上坐标系，数值按 X、Y、Z 排列。正数 `scale` 分别乘原局部缩放，中心为节点自身原点，`offset_m` 按米加到父坐标系内的原平移。写回 glTF 时缩放顺序为 X、Z、Y，平移为 X、Z、−Y。保留原始旋转、材质、贴图和二进制网格。
- 可在帧内加 `"look":{"exposure":0.76}`。允许 direct、fill、sun_angle、warmth、cloud_cover、exposure、bloom、haze、contrast、saturation、shoulder、glare。每帧都以输入的 art 为起点。HDR 环境的照明参数由场景的 field_sky 和 field_sun 决定。
- 使用与 `trace` 相同的相机、灯光和材质参数。默认按原件取景，所有编辑仍用该机位，大幅移位需自行检查是否出画。GLB 自带的透明、贴图及顶点色在当前渲染器中有支持限制，注意 warnings 并单独核对。

```powershell
tuligo iterate source.glb edits.json checked --shot shot.json --preset daylight --no-floor --width 1680 --spp 24 --verify --json
tuligo iterate source.glb edits.json quick --shot shot.json --preset daylight --no-floor --width 1680 --spp 24 --json
tuligo iterate source.glb edits.json full --shot shot.json --preset daylight --no-floor --width 1680 --spp 24 --full-recompute --json
```

## 输出与验收

- 输出目录必须是新路径。根目录保留原件副本、机位、美术和计划。frames 下从 0000 开始。每帧可查看同名 GLB、PNG、JSON 计时、log、局部预览和质量指标。只有整批成功后才写 iterations.json。失败时查最后一帧的日志，在新目录复跑。
- 首帧完整建场。后续比较世界变换，重新计算受影响的三角形、法线、UV，并写入对应显存范围。重建相关材质的底层加速结构和场景顶层加速结构。改变模型或照明后按完整分辨率重新追光。纯后期变化可复用线性图。
- 默认让上一帧的预览生成、检查和下一帧的追光并行，最多保留一项待完成检查。所有检查结束后才写批次报告。验证和全量重算用串行流程。单帧含预览耗时可能重叠，整批时间以 batch_s 为准。png_encode_s 和 png_write_s 分别记录无损编码和向文件系统写入的耗时，后者不代表硬盘持久化时间。
- `--verify` 检查导出文件只有指定节点的变换发生变化，二进制块不变。每次将增量网格的顶点、法线、UV、索引与重新读取 GLB 的全量数据逐位比较。整批释放常驻 Vulkan 场景后，按每帧原始美术参数另启进程完整渲染各版模型，比较 PNG 字节。有任何差异即停止。独立复算耗时记为 `cold_s`，包含在该帧的 `elapsed_s` 中。它不确认历史真实性、材质写实程度或 L4 达标。
- 工程交付需在新版本上重新执行原有的几何检查、独立证据比对和视觉验收。不要将测试用的比例扰动或位移发布为正式修复。

## 测速

在源码目录用 `python experiments/native_iterations.py checked bench --repeats 3`。传入已核实的目录和不存在的输出目录。可用 `--legacy` 指向可信的旧版 waterframe 程序，需同时保留对应发布记录及相容的资源和着色器。旧版只复核相同 GLB 的渲染结果。

脚本交替测试每版全量计算和同一进程复用两条路径。先确保预编译完成。产物与核实批次不一致时不生成 benchmark.json。wall 包括启动、读取、建模、渲染、导出、缩略图和指标。to_png 为 Rust 引擎到 PNG 写完的时间，mesh_and_transform 只统计 CPU 上的世界变换和网格处理。报告各组耗时的中位数之比。独立验证时间、实验脚本比对文件的时间及首次编译不计入加速比。

如需单独测量复用场景的收益，给测速脚本加 `--serial-previews`。两条路径都会等当前帧的预览和检查完成后再启动下一帧。`tuligo iterate` 也支持这个选项。
