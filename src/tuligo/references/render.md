# 离线出图与自动纠错

同一 GLB 已有多台相机时，先用 `tuligo guide batch` 查看计划格式。助手可一次提交全部机位、只试指定局部、核验旧图并从中断处继续。大报告用 `tuligo brief FILE.json --json` 定位未决项。

独立静态 GLB 直接用 `tuligo trace file.glb new_project --preset studio --width 1920 --spp 64 --json` 自动取景光追。另有 daylight、dusk 预设。只想生成项目再调参数时加 --prepare。与参考图固定机位对比用 compare --render，详见 guide reconstruction。快速正交预览用 `tuligo preview file.glb view.png --width 720`。以下是多轮工程光追流程。

材质升级先查 [MaterialCraft](materialcraft.md)。日常交付直接复用可信的材质绑定和已核验基准。只有需要隔离材质影响时，才在同模型、同镜头、同采样下比较无 PBR 与只换材质的版本，再调环境。使用新系列名，保留评估规则副本。记录烘焙、缓存命中及出图分项耗时。历史相机和灯光未变时也要验证。不要根据局部指标换算整体画质提升百分比。

P 指项目。用已有 Rust 和 Cargo、Vulkan KHR 光追显卡、Python 3.11+。工程复测需要 NumPy，执行 Sculta 源文件才需要 sculta。默认项目下保留原始资料，工程和视觉分层。新任务不可沿用别的项目的检查答案、工程参数、取景窗口或环境。

## 创意模型的摄影光影预览

原创角色、玩具、产品等已有可看的 GLB 时，先保留中性检查图，再主动给一张摄影感过程预览。沿用同一模型与材质，不改变已确认的风格或将预览加入正式交付要求。用户禁止图片、要求不看过程，或指定白模、工程图、纯平面等不适合摄影布光的风格时不加。锁定机位或灯光的项目保留原设定。图未验收时明确标注“过程预览，未验收”。

下面是单体物件的试光起点，不是通用画质承诺。在项目中新建 `showcase-art.json`：

```json
{
  "exposure": 0.62,
  "fill": 0.45,
  "direct": 7.0,
  "sun_angle": 2.0,
  "warmth": 0.2,
  "cloud_cover": 0,
  "haze": 0,
  "bloom": 0,
  "grain": 0,
  "studio_set": {"floor_rgb": [0.45, 0.46, 0.48], "roughness": 0.78}
}
```

```text
tuligo preview model.glb check.png --width 720 --json
tuligo trace model.glb showcase --preset daylight --art showcase-art.json --width 960 --ratio 0.75 --spp 64 --azimuth -47 --elevation 27 --json
```

机位和灯光方向需按主体朝向调整；有场景地面时考虑 `--no-floor`。打开 `showcase/rounds/frame1.png`，检查主体大小、接地阴影、高光和暗部，并与中性图核对构件。默认取景过远时，可以复制 `showcase/shot.json` 到新文件，将眼点向目标移动约 15%–25%，再用 `trace --shot 新机位.json` 另开目录渲染；检查是否裁掉主体或阴影，不改变已锁定的检查机位。曝光、高光、色彩或暗部不合适则调整 art，保留原始材质和检查图；不同模型不能保证一套数值通用。

光追不会自动绑定所有 GLB 内嵌贴图。若回执提示贴图警告，核对实际材质名、UV0 与已有绑定；对支持的内嵌贴图，在 art 的 `pbr` 中按实际名称添加 `"材质名":{"asset":"glb:uv0"}`，再检查成图。透明和顶点色另有限制，不能假设这条绑定可修复。若仍无法忠实表现原材质，只展示可用的检查图并说明限制，不把错误颜色的图当作展示效果。处理噪点与亮点。Vulkan 光追不可用时说明限制，可退回 `preview`，不冒称摄影光追。过程图不能证明尺寸、打印性或正式验收通过。

## 皮肤次表面散射

给 `tuligo trace skin.glb new_view --art art.json --spp 1024` 的美术配置添加以下字段。将 Sun 换成 GLB 中的材质名，保留原有的贴图绑定。

```json
{
  "subsurface": {
    "Sun": {"weight": 0.4, "mean_free_path_m": 0.029, "albedo": [0.991, 0.97, 0.898]}
  }
}
```

`weight` 为选择体内光路的概率，`mean_free_path_m` 为以米计的平均自由程，`albedo` 为每次散射的线性 RGB 存活比例。比例范围为 0 到 1。自由程需按模型的实际厚度调整。适用于闭合、朝外、粗糙非金属外皮，同一材质不能同时开折射透射。省略此配置沿用原有光追路径。

光线在同一实例内随机行走，从出射位置重新估计直接和间接光照。当前实现假定均匀介质、各向同性和折射率匹配，使用俄罗斯轮盘终止，最多 32 次飞行。支持普通批次、自适应和参考渲染。散射路径跨越多个表面，开启后关闭基于不透明命中记录的路径复用。强逆光时建议提高采样，在同一几何、相机和灯光下关闭散射做对照。散射配置保存在 Tuligo 美术文件中，通用 GLB 查看器不会自动复现。

## 可直接运行的入口

在 P 准备静态 Plant.glb、shot.json 与 art.json。保留原文件，以副本或新建目录出图。GLB 应是单个内嵌二进制缓冲区，三角网格，节点以米计，Y 向上。程序遍历默认场景节点，转到 Z 向上。先烘焙骨骼、变形、实例扩展和动画。源模型中的贴图和自定义着色器不自动迁移，按材料 ID 映射。标准颜色和粗糙度可读。若按构件标识核验，保持唯一节点名，将元数据写在节点 extras。

```json
{"eye_m":[12,-8,7],"target_m":[3,2,0.6],"lens_mm":38,"sensor_mm":36,"azimuth_deg":120,"elevation_deg":22,"height_ratio":0.5625,"sun_from_right":true}
```

以上仅示意字段。按项目给出眼点、目标、水平画幅、焦距和太阳。目标不能与眼点重合，避免垂直俯视与上方向平行。方位角从 +X 向 +Y 为正。sun_from_right 控制右侧天空暖色散射，只在与太阳相符时启用。无上下文时省略 context。用已有图纸生成工程的两种入口如下。

- 单个 Sculta 脚本可在 shot.json 增加 sculta 字段，值为项目相对路径，首次自动执行 `sculta eval --scene --out Plant.glb model.sculta`。更改几何时启动新版本，保留旧版图模。
- 复跑已发布的分批工程，在空项目副本设置 engineering 对象，字段为 groups、preserved、batch、max_axis_m。用 --rebuild --inputs INPUT 指定 INPUT/Plant.glb 与 INPUT/sculta。需有 module_0000.sculta 等、从 P000000 开始编号的实体、index.json 顺序映射及完全兼容的组装基准。不适合初次新建。逐顶点和索引比对超限时停止。视觉迭代默认只读生成后的 Plant.glb。

art.json 可从下列参数起步。材质、植被和背景详见 [资产](assets.md)。direct 控制直射光，fill 控制天空光，sun_angle 是日盘角直径，warmth 控制直射色温倾向。haze 控制远处雾，scatter 调整中景，sky 控制天幕，glare 与 bloom 控制眩光和高光扩散，shoulder 控制高光压缩。输出宽度设置低于内部渲染宽度时，使用 Lanczos3 缩采样。默认仅输出 RGB16 PNG，预览用 JPEG。

```json
{"exposure":1.08,"fill":1.16,"direct":9.4,"sun_angle":1.7,"warmth":0.6,"haze":0.00068,"sky":1.35,"shoulder":0.5,"bloom":0.16,"cast":0.65,"grain":0.22,"grass":0.55,"grove":0.35,"canopy":0.9,"leaf_spray":1,"wave":1.03,"cross":0.72,"materials":{"rc":{"roughness":0.68}}}
```

```text
tuligo render P --series test --width 1280 --spp 16 --rounds 1
tuligo render P --series look --width 3840 --spp 96 --rounds 3 --audit
tuligo render P --series fine --width 5760 --spp 240 --seed rounds/selected.json --rounds 1
```

--audit 要求已封存 checks.json 和 contract.lock.json，用 tuligo audit 核对。未通过或无法测量会停止，review 必须在交付单列出。要缩采样，将选中的参数复制为 rounds/selected.json，加入 output_width 为 3840。每次换新系列名。源码检出的光追程序使用工程的 build/native，独立安装使用用户的 .cache/aec-studio/target。可通过 CARGO_TARGET_DIR 指定位置。第一次需要可用的锁定依赖，后续只编译变化。预编译着色器在 tuligo/engine/runtime/shaders。必要时用 compile-shaders.ps1 -Source 源码目录 -Slang 编译器重建。来源为 [TruvisRenderer](https://github.com/acccoco/TruvisRenderer/tree/95745ae98ec597b20d36db16d16966f176516766/renderer/shader/entry/renderer/offline_rt) 的 offline_rt 与 post/accum，Slang 2026.11，另有自建 Rust 主程序、深度通道和后期。这个入口不启动图形编辑器。


## 发布版复用与复核

`tuligo render` 每个系列先检查 Rust 源文件、Cargo.toml、Cargo.lock、着色器、平台、工具链版本、构建配置和两个程序的 SHA-256。记录在目标目录的 `release/.aec-release-v1.json`。一致时终端显示 `AEC release verified`，只省略重复的 Cargo 构建检查。生成每版新图后都回读 PNG、评图并生成预览。工程审核可独立运行。缺失或变化时重新执行锁定构建。开发时用 `--check-build` 强制通过 Cargo 检查。工具链、编译器包装器或本地依赖发生未登记的变化时，也应强制检查。若 Cargo 未能修复被替换的可执行文件，停止并在新的可信目标目录重新构建。只使用自己管理的构建目录。

GPU 读回优先选主机可见、一致、可缓存的兼容类型，缺少该类型或分配内存不足时保留原兼容路径。上传与着色器不变。JPEG 保持质量 96，经过 64 KiB 缓冲，成功刷新后才发布。比较两个版本时固定模型、素材、参数和机位，使用空输出目录。分开计量升级构建与日常出图，计到预览和核验完成。比较成图、预览、参数和审核文件原始字节，时间和运行日志单列。

## 光线追踪与精确对照

默认按像素连续计算最多 4 个样本，使用原样本编号、相机抖动和随机数序列，按编号逐次更新浮点均值。每组只写一次结果，最后一组按剩余样本数执行。深度、法线和反照率单独生成。没有跳过像素或样本。日志中的 dispatches 是主采样调度数，SPP 末行是主循环墙钟时间，包括提交、光追、累积与同步。

- 需要和原算法比对时，用相同输入另开系列，在 tuligo render 参数末尾加 `--trace-reference`。此模式每个样本分开提交光追和累积。两模式可分别使用多版出图，重复交付记录按模式隔离。
- 新场景、驱动、编译器或显卡要求字节一致时，在目标环境用最终分辨率和采样数做双跑。两边均从空出图目录开始，不开复用。比较 PNG、预览、材质绑定及核验文件原始字节，另列带耗时的日志与摘要。若不符，用原算法交付，保留两边结果排查。低采样预检不能替代正式比对。
- 重建时 `compile-shaders.ps1` 还会调用 `build_batch.py`，检查上文固定版本的 raygen、累积和推送常量定义，在临时目录加入 `batch.slangi` 并生成 `raygen_batch.spv`。不要直接修改上游或额外打开浮点优化。每次改动分组大小需同步检查 Rust 常量、着色器数组长度、末组和辅助通道，运行 `cargo test --locked --release --bins`，再做正式出图对照。

## Tuligo 分阶段执行

```text
tuligo render P --series inspect --audit-only --sources 原始资料目录
tuligo render P --series build --audit-only --rebuild --inputs Sculta模块集目录 --sources 原始资料目录
tuligo render P --series pair --audit --width 5760 --spp 240 --rounds 1 --seed seed.json --variants grade.json
tuligo render P --series score --rescore-from pair --policy revised-review.json
tuligo project P plan still --series pair
```

- 每行是单独示例。组装必须使用尚无 Plant.glb 的新项目。--inputs 和 --sources 相对调用目录解析，其他参数文件相对 P。--audit-only 核验已有 GLB 无需显卡或编译。--rebuild 先在临时目录调用 waterframe --assemble，已有检查文件时自动要求封存审核。提供 --sources 时逐一核对原件内容。没有检查资料的视觉试片不能声称通过工程审核。
- mismatch 或 unmeasured 阻止出图，拒绝报告位于 cache/rejected-*.json。review 项保留在审核和汇总里。一次批次中同一模型、同一封存规则与同一检查器只全检一次，下一批重新核验。--full-recompute 强制每版独立审核和追光，禁止与 --reuse-from 同用。
- waterframe --post-fields 输出唯一的后期字段表。当前包括 exposure、bloom、haze、contrast、saturation、shoulder、glare、sky、scatter、far_mist、air 和 output_width。sky 只改变背景合成，照明由 direct、fill、warmth 和 sun_angle 等控制。更改内部宽度、相机、样本数、材质或灯光后必须重新追光。使用 --variants 或 --reuse-scene 时，内存最多保留最后一张降噪后的线性 RGB 和深度，每像素 16 字节。--linear-mib 默认 320，超出预算或设 0 则放弃跨帧保留。该值只限制留存层。批次关闭时释放。没有跨进程线性缓存。
- --rescore-from 校验原系列后对当时排名最好的帧重新评分，不改原作和原排名。--policy 指向完整 JSON，未指定则使用当前 review.json。只改 controls 时重算建议；改变 regions、spots 或未知测量规则时，从已核对的 PNG 重新测量和生成预览。恢复成品必须走 --reuse-from，重新评分不会产生新主图。
- 每个系列在项目 cache 内暂存。所有文件校验后，新建 rounds 下的兼容文件，并最后原子提交 cache/proof-系列名.json。只认存在且校验通过的记录。普通失败回滚本次新增文件。进程被强行终止可能留下未提交文件，保留现场并换新系列。不同版本分开提交。记录包含模型、审核、场景、追光、后期、测量、评分的依赖摘要与分支。校验和用于可信本地目录下的损坏检测。旧版记录保留，无法核对的记录不可用于重新评分，重复交付会回退新算。只有原始完整单轮记录可直接重复交付。

## 同机位多版出图与重复交付

连续修改用一次批处理。每份参数都是完整的 art JSON，相对项目目录解析。首张从模型重算，后面按顺序使用相同画布、采样、相机和工程检查，需要追光的版本执行完整光追，纯后期版仅用本次会话得到的线性数据重新生成主图。版本名依次为 run、run_2、run_3。自动反馈使用另一条命令。批次结束释放显卡资源，没有后台服务。

```text
tuligo render P --series run --seed seed.json --variants material.json both.json --width 5760 --spp 240 --rounds 1 --audit
tuligo render P --series tune --seed seed.json --rounds 3 --reuse-scene --width 3840 --spp 96 --audit
```

- 同一个进程内复用不变网格、纹理、实例和 BLAS/TLAS。只改已绑定单一着色变体的 PBR 槽 gain、tint、normal_scale、roughness_mul、metallic_mul 时更新材质表。只改 direct、fill、warmth、sun_angle 时重算天空和重要性采样表。两类修改可以合用。这里的光照参数影响全场，不支持直接替换局部像素。
- 贴图、投影、UV、机位或植被变更需要重建，未知参数变化也回退。运行中锁定文件变化会报错。多轮自动调参保留按原逻辑生成的停止、回退和评审结果。强制全量对照时另起新系列并指定 --full-recompute。
- 仅在用户要求重复交付完全相同的成品时使用下列流程。第一条创建单轮交付及核验记录。批处理会自动记录每个版本。第二条先核验，命中时直接返回旧文件路径，未命中则按新系列名从模型重算，不覆盖原文件。不要将记录命中视作人工签审。盲测和要求全量重算时禁用此选项。

```text
tuligo render P --series first --seed seed.json --rounds 1 --audit --width 5760 --spp 240 --record-proof
tuligo render P --series fallback --seed seed.json --rounds 1 --audit --width 5760 --spp 240 --reuse-from first
```

记录位于项目 cache/proof-系列名.json，每个版本只保留一份小型摘要。检查输入、参数、机位、材质、设备与驱动、程序、着色器、工程审查选项和全部交付文件。使用相同的引擎安装路径和 CARGO_TARGET_DIR。设备识别不可用时保留渲染功能并关闭跨进程交付复用。只信任自己管理的工程与构建目录。若要重复打开其他路径下的成品，优先按原入口核验，不手改记录。tuligo project 可直接检查此记录，见 [项目登记](build.md)。

## 如何让下一轮真正针对问题

先锁机位。review.json 中 regions 是实图归一化左上与右下坐标，spots 是四个原尺寸对照裁切中心。避开裁边和不同物体，必要时缩小窗口。按真实问题设置 controls，目标来自已确认样片或项目标准。不可用同一组阈值跨项目评分。示例用于说明测量方式。

```json
{"regions":{"grass":[0.4,0.7,0.51,0.82]},"spots":[[0.3,0.4],[0.7,0.5],[0.45,0.75],[0.52,0.22]],"controls":[{"metric":"grass.edge","range":[0.015,0.028],"control":"grain","gain":10,"step":0.1,"bounds":[0.12,0.65]},{"metric":"frame.clipped","range":[0,0.012],"control":"exposure","gain":-3,"step":0.1,"bounds":[0.6,1.5]}]}
```

- mean 是预览亮度均值，span 是亮度第 90 与 10 百分位差，edge 是平均相邻亮度差。clipped 统计亮度不低于 0.985 的比例，crushed 统计低于或等于 0.035 的比例。chroma 定义为最大和最小颜色通道差的均值。均基于显示编码，不能用作物理亮度、感知质量或真实度证明。
- control 必须是 art.json 中已有的数值。gain 正值表示提升参数会增大观测量，负值反之。偏差乘 gain，受单步上限 step 和总范围 bounds 限制。优先使用不同控制量，避免冲突。无项目规则时只处理大面积高光溢出。每次运行复核模型和机位摘要。进入区间、无可调参数、连续两次未改善或预算耗尽即停止。
- rounds 里逐轮保存参数、日志、图、裁片、指标和 summary。band_error 是超出各目标范围的距离除以区间宽度后的加权和，仅用于排序排查。打开全图和 1:1 局部，重点比较反射连续性、草地条纹、树冠轮廓、接地、管廊和栏杆。遇到周期性缺陷要回到纹理或资产生成器。只有视觉复核后才能定稿。将同采样结果和追加高采样结果分别报告，区分重建、渲染、出图、复查和首次开发用时。
