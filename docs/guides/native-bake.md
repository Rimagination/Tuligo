# Tuligo Native 六视角投影与 PBR 烘焙

`project` 和 `bake` 在 CPU 上用 Rust 执行。只有下面的 `trace` 渲染需要 Vulkan 光追。输入使用单内嵌缓冲区的静态三角网格 GLB。所有输出目录都要用新名字，原模型和贴图保持不变。

## 从模型到可复用 GLB

在仓库根目录把 `model.glb` 换为本地模型。先在 `plan.json` 写入 `{"size":1024,"view_size":768,"padding":4}`，可以直接重烘焙现有的不透明材质。要从参考图投射花纹，先导出六个机位的辅助图，按下节修改计划。单独执行 `bake` 也会在内存中建立全部六个深度缓冲区。

```powershell
$tool = ".\dist\native\tuligo-native.exe"
& $tool project model.glb guides --size 768 --json
& $tool bake model.glb plan.json baked --json
& $tool trace baked/model.glb render --stream-glb --width 960 --height 720 --spp 64 --json
```

`guides/views/cameras.json` 记录中心、跨度、朝向和图像横纵轴。六组 16 位 PNG 包含世界法线、世界位置和深度。使用 Z 向上的米制坐标，相机位于下列方向，朝向包围盒中心。正交画幅是最大边长的 1.04 倍。

|视角键|相机所在方向|图像向右|图像向下|
|---|---|---|---|
|front|−Y|+X|−Z|
|back|+Y|−X|−Z|
|left|−X|−Y|−Z|
|right|+X|+Y|−Z|
|top|+Z|+X|−Y|
|bottom|−Z|+X|+Y|

通道除以 65535 后，位置为 `center_m + (rgb - 0.5) * span_m`，法线为 `2 * rgb - 1`，透明处无命中。深度为到近裁剪面的距离除以跨度，0 表示背景。用原模型和同一画幅制作正交参考图，保持透明背景，勿剪裁或加透视。辅助图中的世界法线不能直接当作表面细节法线。

## 普通模型自动上材质

在计划中写 `{"finish":"auto"}` 即可把不透明静态 GLB 的素色材质变成内嵌 PBR 贴图。原生引擎按材质名称、金属度与粗糙度选择规则，按模型世界坐标和法线生成纹理，无需提前展开 UV。已有底色、金属粗糙度或法线贴图的材质默认保留原有 UV 和贴图。已有 `materials` 投射计划时，手工指定的贴图优先。只有显式添加 `views` 时才对所选的已有贴图继续投射。计划不写 `finish` 时保留原有烘焙流程。

在仓库根目录执行下面的例子。每次修改都使用原始 GLB，烘焙结果会把选中的材质合入同一张图集。

```powershell
$tool = ".\dist\native\tuligo-native.exe"
& $tool model examples/lamp/model.json lamp.glb
& $tool bake lamp.glb examples/lamp/finish.json lamp-auto --json
& $tool bake lamp.glb examples/lamp/finish-swatch.json lamp-fabric --previous lamp-auto --json
& $tool trace lamp-fabric/model.glb lamp-view --shot examples/lamp/shot.json --art examples/lamp/art.json --width 800 --height 750 --spp 48 --stream-glb --json
```

要在一次调用内完成烘焙和光追，可将上面的第二步到第四步替换为以下命令。

```powershell
& $tool trace lamp.glb lamp-brass --bake examples/lamp/finish-walnut.json --shot examples/lamp/shot.json --art examples/lamp/art.json --width 800 --height 750 --spp 144 --json
```

可用对象代替 `"auto"`，只写需要调整的材质。省略的槽仍自动选择，值为 `false` 的槽不生成程序纹理。顶层 `select` 可将整个操作限制到指定材质。以下示例只处理木质表面，并在朝上的位置增加薄灰，在距该材质最低点 3 厘米内加深颜色。

```json
{
  "size": 1024, "select": ["Walnut"],
  "finish": {
    "Walnut": {
      "kind": "wood", "seed": 7, "scale_m": 0.06,
      "variation": 0.45, "relief": 0.035, "dust": 0.08, "foot_m": 0.03,
      "color": [0.43, 0.24, 0.14], "roughness": 0.4, "metallic": 0
    }
  }
}
```

- `kind` 可选 `auto`、`wood`、`metal`、`stone`、`glaze`、`fabric` 和 `matte`。名称和数值只提供启发式判断，未识别的名称建议手动指定。材质类型决定纹理规律，默认继承模型的底色、粗糙度和金属度。改变材质类别时可一并覆盖这三个值。颜色用 0 到 1 的 sRGB。
- `scale_m` 控制纹理尺度，`variation` 控制明暗变化和相关的粗糙度变化，`relief` 控制法线起伏。参数单位来自世界坐标，模型单位应为米。多件物体共享材质时 `foot_m` 使用该材质的整体最低点。程序纹理不会增加实际几何起伏。
- 在槽内添加 `"swatch":"sample.png"`，可用 `"region":[x,y,width,height]` 指定左上角起算的像素区域。PNG 或 JPEG 路径相对于计划，透明度低于 128 的像素被忽略。至少需要 16 个有效样本和 16 个有覆盖的图集像素。选择光照均匀的材质小样，避免背景、投影和强反光。不能同时启用 `views`。
- 校色对比每个 sRGB 通道的 7 个分位点，用有界线性拟合调节颜色与对比度。`report.json` 的 `finish` 字段记录规则和拟合前后 0 到 255 色阶的分位点均方根误差，计算发生在图集边缘填充前。这项误差仅衡量颜色分布，无法判断空间纹理、真实反射率和光源。粗糙度、法线和金属度不从色样推断。
- 反复调参时首轮设置 `"cache":true`。后续 `bake --previous 旧目录` 校验源 GLB、选区、图集参数和缓存内容，再复用 UV 及未改槽的原始采样。改色样时仍读取新图并重新拟合。缓存只适用于无 `views` 和 `materials` 的程序材质计划，默认关闭。辅助文件 `surface.bin` 约占每个图集像素 11 字节、每个源三角形 24 字节，无需随 GLB 分发。完整 GLB 仍会重新编码。

运行 `python experiments/native_finish.py 输出目录` 可对台灯做同机位出图和三轮交替计时，并比较全量和局部重算的 GLB 与三张 PNG。曼哈顿入口局部材质示例见 `experiments/native_city_finish.json`。

### 木纹、织纹和边角处理

`wood` 默认让纤维沿世界 Z 轴延伸，加入宽窄变化和孔隙。`fabric` 分开生成经纬线。两种程序纹理都可以离线使用。下面的示例另外加载仓库中的木桌和粗亚麻小样，分别用于木座和灯罩。

```powershell
& $tool trace lamp.glb lamp-grain --bake examples/lamp/finish-grain.json --art examples/lamp/art.json --shot examples/lamp/shot.json --width 800 --height 750 --spp 144 --json
& $tool bake lamp.glb examples/lamp/finish-linen.json lamp-linen --json
```

- 在材质槽内添加 `detail`，用 `basecolor` 指定必需的非全黑底色图。采样按图像平均亮度归一化，保留设定的主色。可再提供 `roughness` 和 `normal`，用 `normal_scale` 控制法线强度。`normal_format` 默认为 `OpenGL`，也可用 `DirectX`。`tile_m` 为世界空间平铺宽度，默认 1 米。文件相对于计划解析。与 `detail` 同级的 `detail_mix` 在 0 到 1 之间，默认 0.65。可用 `swatch` 在采样后统一校色。
- 同路径替换细节贴图时，缓存根据解码后的像素和尺寸识别变化。`report.json` 的 `finish` 中记录 `detail_sha256`。这一版需要重新构建旧版缓存。
- `wear` 控制凸边磨亮，`grime` 控制凹边积污，强度均为 0 到 1，默认关闭。`edge_m` 控制影响宽度，单位为米。只在同一图元内匹配反向共享边，忽略平面分割线、平缓折角和开放边界。`crease_edges` 记录参与处理的折边数量。朝上的表面按顶视深度图估算遮挡，被遮挡处的 `dust` 强度降到 18%。这种近似无法模拟风雨或真实的积灰过程。

用 `python experiments/native_finish_detail.py 输出目录 --previous-engine 旧版引擎路径 --engine 新版引擎路径 --runs 3` 复测。脚本使用相同输入和相机，交替计时全量烘焙，并用同一新版渲染器预热后交替计时出图。已有 `outputs/native-city/compare/entry/city.glb` 和配套机位、灯光时，还会运行 `experiments/native_city_weathering.json`，校验玻璃材质及其原始 UV 和贴图。

## 计划文件

以下示例只覆盖名为 Jade 的材质。文件相对计划文件解析，未使用的输入可移除。

```json
{
  "size": 1024, "view_size": 768, "padding": 3, "power": 3.0,
  "uv": "auto", "select": ["Jade"], "export_views": false,
  "materials": {
    "Jade": {"basecolor":"tile.png","normal":"n.png","mr":"mr.png","tile_m":0.14}
  },
  "views": {
    "front": {"basecolor":"front.png","opacity":0.8,"mask":"mask.png","roughness":0.38},
    "top": {"basecolor":"top.png","metallic":0.6,"normal":"detail.png","normal_format":"OpenGL"}
  }
}
```

- `select` 按完整材质名匹配，缺省选中全部。所有选中部件共享一张图集，参考图应用于其中所有可见表面。其他部件也参加深度遮挡。
- `uv` 默认为 `auto`，按连通面与主轴分图、拆分重叠并打包，接缝处按需拆分顶点。使用 `uv0` 时，所选部件须已有互不重叠的 [0,1] UV0。冲突检测在纹素中心进行，亚像素重叠可能漏检。
- `size` 取 32–4096，默认 1024。`padding` 取 0–16，默认 4 像素。`view_size` 取 16–2048，默认 512，建议与 project 的尺寸一致。`export_views` 为 true 时在烘焙目录同时保存辅助图。
- 未指定 `materials` 的材质沿用原 GLB 的基础系数和支持的内嵌 UV0 贴图。平铺材质需要 `basecolor`，按 `tile_m` 米在世界空间重复，默认 1 米。可见方向按法线余弦的 `power` 次幂加权，取 1–16，默认 4。未命中时平铺材质使用三平面混合。大指数可减轻细线重影，也使方向切换更明显。
- `views` 可提供任意一至六个视角，仅在朝向相机且通过深度测试的表面混合。颜色 alpha、遮罩红通道和 `opacity` 相乘控制覆盖。多图按方向权重与覆盖率归一化，最大覆盖率控制与基础层的混合。隐藏处保留基础层。
- 颜色图按 sRGB 解码后在线性空间混合，`tint` 为线性 RGB 乘数。MR 贴图的 G 通道为粗糙度，B 通道为金属度。单独提供的 `roughness`、`metallic` 可用 [0,1] 数值或灰度图，会覆盖 MR 对应通道。数据图按线性值读取。法线可选 `OpenGL` 或翻转绿色的 `DirectX`，`normal_scale` 为 0–8。视角细节图以图像右、下方向为切线轴，经世界空间转换到输出 UV 的切线空间。

## 第五阶段的纹样处理与体积控制

- 在自动 UV 且 `padding` 至少 2 像素时，按几何共享边对齐平滑表面上两侧图集的双线性采样。只修正底色及 MR，避免混合来自不同切线坐标系的法线。`uv0` 模式保持用户的接缝设置。`matched_seams` 记录匹配的平滑切边数。
- 顶层参数 `deghost` 为 0–1，默认 1。对平铺投影和参考图比较线性底色、粗糙度、金属度及法线斜率。在方向分歧大时增强主要方向，接近时沿用原平滑融合，所有通道共用调整后的权重。设为 0 可回到原方向权重。线条不对齐时单纯增强权重可能让线条在交界处中断。
- 连续绕身的平铺花纹可设置 `materials.Jade.projection` 为 `cylinder_z`。它按该材质全部三角面的水平包围盒确定圆心，以平均半径估计周长，再把水平重复次数取整来闭合接缝。垂直尺度仍由 `tile_m` 决定，六视角参考图仍按原有遮挡和权重叠加。此模式会改变纹样走向，轴心附近可能收束。离散物体共用材质或大面积水平顶面优先使用默认的 `triplanar`。
- 顶层 `compression` 默认为 `compact`，用 Paeth 预测和标准 PNG 压缩。预览迭代可设为 `fast`，使用 Sub 预测和快速编码。两种模式保持相同的图集分辨率和解码像素。报告中的 `texture_bytes` 只包含三张 PNG，`bytes` 是含有图集的整个 GLB 文件。
- GPU 渲染在静态场景的工作线程中提前解码首批内嵌贴图，最多 12 × 1024² 个像素。超出部分继续分批，单张超大图单独上传。非 sRGB 图像仅在对应通道逐像素恒定且 alpha 完全不透明时才使用 R8/RG8，通过 Vulkan 视图还原原通道。每批只提交一次。首帧 JSON 的 `edit.scene.textures` 记录预解码、同步解码、上传时长和上传字节。`embedded_s` 是设备就绪后处理内嵌贴图的时间，预解码与打开设备并行，不能把这两项相加解释为实测等待时间。上传字节不代表实际显存占用。

翠鸟示例使用与上节相同的三张平铺贴图。

```json
{
  "size": 1024, "view_size": 768, "padding": 3, "power": 3,
  "select": ["Jade"], "compression": "compact", "deghost": 1,
  "materials": {
    "Jade": {"projection":"cylinder_z","basecolor":"tile.png","normal":"n.png","mr":"mr.png","tile_m":0.14}
  }
}
```

## 输出和边界

`model.glb` 内嵌 `basecolor.png`、`mr.png` 和 `normal.png`，并在目录保留相同 PNG。MR 红通道固定为 255。Tuligo 渲染时自动绑定带 `extras.tuligo_baked` 标记的图集。旧材质槽上的着色覆盖需要移除，避免继续引用旧槽。请用 trace 检查 PBR 效果。

`report.json` 给出面数、图集、分段计时和覆盖统计。`texels` 不含边缘扩展，`multi_view` 表示多个有效方向，`hidden` 表示没有有效方向，`painted` 只计来自 views 的覆盖。纯平铺测试中 painted 为零属正常。`subpixel_faces_without_own_texel` 表示没有独立纹素的细面，数量较多时可提高分辨率或缩小选择范围。

当前面向不透明静态材质。先应用骨骼、变形和实例扩展，解压网格并内嵌图像。未选中的透明表面也按实心遮挡处理。选中材质会合并，原有顶点色、发光、AO 和扩展材质特性不参与烘焙，切线需由读取端按新 UV 推导。保留原缓冲区并追加 UV、图集和必要的顶点流会增加 GLB 体积。参考图需自行提供，接口不生成或推断照片内容。

## 复现实测

仓库中 `src/tuligo/engine/runtime/examples/pbr_review.rs` 指定三份本地模型路径，需要这些原始文件。以下命令在仓库根目录执行，旧程序使用第四阶段之前的本机构建。使用全新的输出路径。若用同一新版程序传入两个参数，比较的是同一程序中的旧投影与烘焙模式。

```powershell
cargo build --release --offline --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml --target-dir build/native --example pbr_review --example pbr_repeat --example pbr_seams --example pbr_projection
$bin = "build/native/release/examples"
$old = "build/pbr-review/before.exe"
$new = "dist/native/tuligo-native.exe"
$out = "outputs/pbr-repro"
& "$bin/pbr_review.exe" $old $new $out 3 64
& "$bin/pbr_repeat.exe" $old $new $out
& "$bin/pbr_seams.exe" $out
& "$bin/pbr_projection.exe" $new $out
```

首帧测试预热后交替启动进程，常驻测试每侧剔除第一帧并检查五次全画面重算。重复烘焙逐字节校验三张贴图与 GLB。接缝检查针对这三份无节点变换的紧密排列网格，统计主轴变化边上的双线性底色差。最后一项按六视角位置图生成有色金属纹样，属于独立的回投示例。

## 从第四阶段复现第五阶段对照

先保留第四阶段可执行文件和上面的输入目录，使用全新的输出目录。三份原始 GLB 的相对路径、材质、镜头与灯光均来自第四阶段结果。需要从 Tuligo 仓库根目录运行。

```powershell
cargo build --release --offline --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml --target-dir build/native --example pbr_phase5 --example pbr_phase5_audit --example pbr_seams
$bin = "build/native/release/examples"
$old = "build/pbr5/v4.exe"
$new = "dist/native/tuligo-native.exe"
$out = "outputs/pbr5-repro"
& "$bin/pbr_phase5.exe" $old $new outputs/pbr-review $out
& "$bin/pbr_phase5.exe" $old $new outputs/pbr-review $out --extend-bird
& "$bin/pbr_phase5.exe" $old $new outputs/pbr-review $out --steady-bird
& "$bin/pbr_phase5_audit.exe" $new $out
& "$bin/pbr_seams.exe" $out
```

`timings.json` 记录三次独立烘焙和四轮交替启动的 studio 实测。`--extend-bird` 将翠鸟的三条路径扩展到八轮。`--steady-bird` 再独立按旧、新、新、旧顺序启动四次，每次丢弃首帧后连续渲染 30 帧，结果保存在 `steady.json`。每轮包含一个场景加载帧及五个不同机位的常驻帧，固定 64 spp。翠鸟附带旧程序直接按面投影的控制组和独立的三平面去重影图。`audit.json` 记录相同旧 GLB 经新旧运行时渲染的 16 位通道误差及翠鸟金属度分布。后者包含图集的边缘扩展。`seams.json` 的 after 字段是新烘焙结果，before 代表旧的按面投影。比较第四、第五阶段时应取两份 seams.json 中的 after 字段。

## 第六阶段 · 同时烘焙与打开设备

静态 GLB 可以直接执行 `trace --bake` 或 `studio --bake`。在输出目录中同时得到完整的 `baked/model.glb`、三张贴图、烘焙报告、渲染图和计时。不再需要先独立烘焙、再以新进程读取烘焙结果。已有烘焙模型且材质没有改变时，直接渲染已有 GLB 可省去重复烘焙。

以下命令使用仓库上一阶段的翠鸟样本。将路径替换为自己的静态 GLB 与计划时，确保选择的材质名存在。命令行计划路径相对当前目录，贴图相对计划所在目录。

```powershell
$tool = ".\dist\native\tuligo-native.exe"
$q = "outputs/pbr5-final/bird"
& $tool trace output/native-production/Kingfisher/shot-001/Plant.glb outputs/bird-shot-06 --bake "$q/bake.json" --art "$q/after-art.json" --shot "$q/shot.json" --width 960 --height 720 --spp 64 --json
```

`studio` 工程使用原始 `glb` 和 `views`，将相同的 `--bake PLAN.json` 参数传给 studio。该选项自动使用内存传输，保留 baked 资产，不再额外写出 Plant.glb。模型配方、动作、视频、动态节点和白模着色不支持这条组合路径。单独的 `bake` 保持纯 CPU 执行。

### 计时与性能取舍

- 组合路径启动独立渲染工作进程，在父进程解算图集时打开 Vulkan。就绪信号发出后才读取场景和 GLB。设备开启与烘焙的耗时存在重叠，不能相加。驱动开启时间仍会受到休眠、设备状态和其他工作负载影响。未修改系统驱动设置，未安装常驻后台服务。
- `manifest.json` 的 `metrics.device_open_s` 记录打开设备的时长。`metrics.resident_render` 给出场景常驻且实际重新渲染帧的数量、中位数、P95、最慢时间和从 0 开始的帧号。首帧与仅调色帧单独计数。没有符合条件的帧时该项为 null。
- `frames/000001.json` 等记录 `gpu_pipeline_guides_trace_copy_s`、`denoise_s`、`tone_resize_s`、`png_encode_s` 和 `png_write_s`。调色与尺寸变换合计包含缓冲区清理。PNG 使用纯 Rust 按行带并行编码，压缩字节和文件大小可能变化。比较画面时应比较相同色深的解码像素。
- 烘焙的 `timing.png_s` 是单列的 PNG 编码时间，`timing.pack_write_s` 是余下的打包、检查与写盘。与旧版的 `pack_write_s` 对照时需把这两项合并。4K 图集仍需较大的系统内存，三张图共用工作线程并限制同时编码的行带数量。

### 复现第六阶段

在仓库根目录执行，保留 `outputs/pbr5-final` 中的模型清单、原输入和参数，使用新的输出目录。第五阶段基线使用当时归档的 release 程序。启动实验前尽量减少其他 CPU 和 GPU 工作负载。

```powershell
cargo build --release --offline --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml --target-dir build/native --example pbr_phase6 --example pbr_phase6_summary
$bin = "build/native/release/examples"
$out = "outputs/pbr6-repro"
& "$bin/pbr_phase6.exe" build/pbr6/v5.exe dist/native/tuligo-native.exe outputs/pbr5-final $out
& "$bin/pbr_phase6_summary.exe" $out
& "$bin/pbr_phase6.exe" build/pbr6/v5.exe dist/native/tuligo-native.exe outputs/pbr5-final $out --steady
```

三个模型均执行原尺寸及 4096² 烘焙，每版每档各 3 次。原尺寸比较每次输出的可重复性，4K 每轮直接对比三个解码通道图，校验后释放临时文件。每个模型执行 4 轮新旧交替启动，每次从已有 GLB 出 1 张首帧及 10 张全图重算的常驻帧。另测 4 轮独立烘焙加 trace 与组合 trace 的完整进程墙钟时间。每轮保留计时与最大像素差，第一轮保留全部渲染图。结果在 `results.json`，汇总表为 `summary-ms.json`，该表所有时长均已换算为毫秒，部分字段沿用引擎中的名称。`--steady` 在已有结果目录中追加一次独立长序列复测，按旧、新、新、旧的顺序每个模型执行四次，每次保留 30 帧常驻计时，逐帧记录写入 `steady.json`，临时帧目录在校验后释放。
