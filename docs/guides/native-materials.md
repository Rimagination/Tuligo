# 在 Tuligo Native 中使用 PBR 材质

`trace`、`animate`、`studio` 和 `film` 直接用 Rust 将贴图交给 Waterframe。材质槽按 GLB 完整材质名匹配，区分大小写。先确认材质名，再为每个槽选择 `generate`、`maps` 或 `asset` 中的一种来源。CPU 的 `preview` 展示基础材质系数和内建渐变，检查 PBR 纹理请用低采样的 `trace`。目前 AO 强度调制线性底色，也会影响直接光照。

要将多视角参考图或平铺材质写进模型，参见[六视角投影与 PBR 烘焙](native-bake.md)。

对纯色 GLB，可从 [自动上材质](native-bake.md#普通模型自动上材质) 开始。用 `{"finish":"auto"}` 输出带底色、金属粗糙度和法线的 GLB，或为指定材质提供颜色样本。

## 用内置示例试一遍

在仓库根目录执行以下 PowerShell 命令。示例取原生台灯模型的 `Enamel` 材质，在 Vulkan 上生成带细微起伏的陶釉。所有输出文件和目录都应为新名字。

```powershell
$cli = '.\dist\native\tuligo-native.exe'
& $cli example lamp-project.json
$project = Get-Content -Raw lamp-project.json | ConvertFrom-Json
$project.model | ConvertTo-Json -Depth 64 | & $cli model - lamp.glb
@'
{
  "pbr": {
    "Enamel": {
      "tile_m": 0.16,
      "generate": {
        "size": [512, 512], "seed": 17, "finish": "stoneware",
        "color": [0.63, 0.78, 0.8], "roughness": 0.32, "relief": 0.004
      }
    }
  }
}
'@ | & $cli trace lamp.glb ceramic-test --art - --width 640 --spp 8 --json
```

`generate.color` 使用 0 到 1 的 sRGB。支持的纹理为 `plain`、`glaze`、`linen`、`walnut`、`walnut_axial`、`stripe`、`stoneware`。可调 `seed`、`cells`、`variation`、`pores`、`relief`、`roughness` 和 `metallic`。每边 16 到 4096 像素，面积最多 8,388,608 像素。每个生成槽在开始渲染前烘焙一次，三张 PNG 留在输出目录。

## 本地贴图和 UV

下面是一个可以放入 `--art` 文件的配置。用 `studio` 时把同样的对象放到项目的 `art` 字段。相对路径从该 JSON 所在目录解析，从标准输入读取时使用工作目录。

```json
{
  "pbr": {
    "Copper": {
      "maps": {
        "basecolor": "brass/color.jpg",
        "normal": "brass/normal.png",
        "roughness": "brass/rough.png",
        "metallic": 0.96,
        "ao": "brass/ao.png"
      },
      "normal_format": "OpenGL",
      "ao_strength": 0.5,
      "tile_m": 0.12,
      "normal_scale": 0.7
    }
  }
}
```

| 输入 | 读取方式 |
| --- | --- |
| `basecolor` | 必填，sRGB PNG 或 JPEG。每边最多 8192 像素，面积最多 33,554,432 像素。其余外部通道缩放到这张图的尺寸。 |
| `normal` | 切线空间法线，默认 OpenGL。设 `normal_format` 为 `DirectX` 可翻转绿色通道。缺省使用平面法线。 |
| `roughness`、`metallic` | 线性灰度图的红通道，或 0 到 1 的常量。默认粗糙度约 0.5，金属度 0。 |
| `mr`、`orm` | 两种打包方式任选其一。G 为粗糙度，B 为金属度，单独提供的粗糙度或金属度会覆盖对应通道。仅 `orm` 使用 R 作为 AO。 |
| `ao` | 单独的遮蔽图，和 `orm` 二选一。按 `ao_strength` 在**线性空间**调暗底色，默认强度 1。此近似也会影响直接照明，已有烘焙阴影时宜降低强度。 |

默认使用按面朝向选择的世界坐标投影，`tile_m` 为重复周期，范围 0.01 到 500 米。优先使用显式值，其次是库中记录的尺寸，均未提供时用 1 米。`cylinders` 可列出需要环绕展开的竖直圆柱节点名，`grade_m` 用来对齐近地面风化带。需要沿用网格自带的 UV 时设 `"projection":"uv0"`，并移除上述世界坐标参数。

用 `"asset":"glb:uv0"` 指定内嵌贴图时，底色、金属粗糙度和法线三种通道至少提供一个。材质名须唯一。使用浮点 `TEXCOORD_0`，两个方向都采用重复采样或都采用边缘钳制。不读取外部 URI 或纹理变换。原生渐变和局部染色生成的 `tuligo_ramp` 材质会自动绑定，显式配置优先。`art.clay=true` 会跳过绑定。

## 复用建筑场景的相机、材质和灯光

用 `trace model.glb take --shot camera.json --art lighting.json --no-floor` 渲染。相机使用米和 Z 轴向上坐标，`shift_x`、`shift_y` 均按传感器**宽度**计，默认零。正 X 让主体左移，正 Y 让主体下移。举例，宽 2464 像素时，`shift_y=-0.022` 让光轴落点上移 54.2 像素。可在 `lighting.json` 中组合以下选项，文件路径相对这份配置解析。

```json
{
  "glb_materials": true,
  "environment": {"hdr":"daylight.hdr","rotation_deg":5,"strength":0.7},
  "direct": 2.5,
  "sun_angle": 1.4,
  "sky_radiance": 1,
  "area_lights": [
    {"center_m":[0,0,6],"half_u_m":[2,0,0],"half_v_m":[0,-1,0],
     "radiance":[1.5,1.45,1.4],"visible_glossy":false}
  ],
  "materials": {
    "Glass":{"coverage":0.35},
    "Water":{"ripples":true,"uv_scale":1.6},
    "Pavers":{"mottling":0.25}
  }
}
```

- `glb_materials` 读取 GLB 的材质因子、内嵌贴图、作者法线、常量自发光和发光强度。静态模型如有重名会在工作副本里加索引。薄层采用随机覆盖率，主光线和阴影都参与。`MASK` 使用 `cutoff`，`BLEND` 采用底色 alpha。`coverage` 可手工指定覆盖率，折射材质请使用 `transmission` 和 `ior`。复杂节点树和发光贴图需要另行转换。
- `environment.hdr` 接受 2:1 的线性 Radiance 全景，最大宽度 8192。零旋转时图像中心朝 +X。太阳方向取自相机文件的 `azimuth_deg` 和 `elevation_deg`。使用 HDR 时默认不额外加太阳，`direct` 控制附加太阳强度。`softboxes` 与 HDR 互斥。
- `area_lights` 是单面矩形灯，半轴向量的叉积指向被照面，`radiance` 为线性 RGB 辐亮度。`visible_glossy` 默认开启，设为 `false` 可让补光灯只贡献漫反射。程序水纹和斑驳底色适用于无贴图的表面，`uv_scale` 越大，纹理越细。
- 若主模型缺少重复配景，可用 `"context":"campus/context.json"` 代替默认地面。清单只有一个 `meshes` 数组，每项包含 `file`、顶点数 `n`、`mat`（`rgb`、`r`、`m`）及可选的 `instances`。实例是列主序、可逆的 4×4 仿射矩阵，每个矩阵用一维数组表示。二进制文件置于清单目录内，先写小端 float32 XYZ，再写小端 uint32 三角形索引。各批次通过 `bg_0`、`bg_1` 等材质名调整。

## 幕墙、浅水和薄叶

在美术配置的 `materials` 中按材质名选择光学模型。下例的系数仅作起点，场景按米建模。

```json
{
  "materials": {
    "Panel": {"coat_f0": 0.04, "coat_roughness": 0.035, "panel_warp": 0.0015},
    "Leaf": {"leaf_transmission": 0.18},
    "Pool": {
      "ripples": true, "uv_scale": 1.2,
      "water_layer": {"ior": 1.333, "extinction_per_m": [3, 1.4, 1.2], "scatter": [0.004, 0.03, 0.025]}
    }
  },
  "wave": 0.65, "breeze": 0.5, "grove": 0.25
}
```

- `coat_f0` 是正视方向的中性反射率。镀膜粗糙度和面板法线扰动独立于底层颜色，扰动可设 0 到 0.1。底层可用 `coverage` 做薄玻璃近似。反射需要镜头外的物体或环境图。
- `leaf_transmission` 在 0 到 1 之间，将一部分能量分配到叶片背面的漫透射。`grove` 调节重复植被实例之间的色差。细枝、叶片轮廓和层次仍取决于原模型。
- `water_layer` 用于从水面上方看浅水池。以菲涅耳反射和折射方向采样，沿水下光程按通道指数衰减，`scatter` 给出长光程趋近的线性颜色。水面下需要实际的池底或物体。近似模型跳过薄壳背面，追踪到第一个水下表面，未模拟多层介质、体积多次散射或焦散。
- 每个材质只选一种光学模型，避免同时配置 `transmission`。水层覆盖普通透明度，不能与 `cutoff` 或次表面散射共用。

若细叶或百叶窗在降噪后偏软，可在美术配置顶层设置 `"microcontrast": 0.25`。默认 0，最高按 1 处理。它在景深与运动模糊之前调整线性亮度，保持像素色比，并将结果限制在周围像素亮度范围内。建议用原尺寸检查高光边缘及噪点，材质本身缺失的细节需要补模或贴图。

## 同一布景渲染多张静帧

`tuligo-native studio project.json frames-out --stream-glb --json` 可让多个机位复用几何、纹理和加速结构。

```json
{
  "glb": "building.glb", "art": "art.json", "floor": false,
  "views": [
    {"width": 1600, "height": 1000, "spp": 24, "shot": {"eye_m": [1,-60,32], "target_m": [0,0,10], "lens_mm": 31}},
    {"width": 1024, "height": 768, "spp": 32, "shot": {"eye_m": [3,15,2], "target_m": [-2,34,1], "lens_mm": 23}}
  ]
}
```

每个视角独立指定分辨率和采样上限，太阳设置须一致。`views` 与动画、绑定、调色及顶层机位或尺寸参数互斥。`manifest.json` 中顶层尺寸和采样数对应首图，`views` 按输出顺序记录全部镜头，逐张计时见 `frames/000000.json` 等文件。`build_scene_s` 包含首次设备初始化，后续机位只需更新相机和必要的输出缓冲。

静态 `trace` 和 `studio` 可加 `--stream-glb`，通过进程管道传递校验过的模型，省去输出目录中的 `Plant.glb` 工作副本。需要独立工作副本时省略此选项。使用节点动画、布料或骨骼时仍保留工作副本。

## 复用本地材质库

```json
{
  "pbr_catalogs": ["src/tuligo/assets/field43/catalog.json"],
  "pbr": {
    "Enamel": {
      "asset": "mat.field.marble_01@1", "tile_m": 0.21,
      "finish": "limewash", "variation": 0.7, "weather": 0.4
    }
  }
}
```

此例假定 JSON 放在仓库根目录。也可省略 `pbr_catalogs`，传入 `--library src/tuligo`，会从该目录下的 `assets`、`assets/engineering` 和 `assets/field43` 读取存在的 `catalog.json`。同一 ID 在不同目录重复会报错。库中 `file` 相对目录文件解析，材质记录 `kind=material`，通道引用 `kind=texture`。加载时核对 `unit=m`、来源、许可与 SHA-256。输出的 `assets.lock.json` 只记录本次使用的库条目，`bindings.json` 记录本机实际解析的路径，分享工程时仍需提供可分发的贴图和原始配置。

材质槽顶层的 `finish` 是附加的表面处理，可用 `raw`、`mineral`、`flagstone`、`limewash`、`base_stone`、`old_paving`、`drum_stone`、`formwork`、`asphalt`、`wear`。选用 `asphalt` 时可以通过同级的 `asphalt_map` 指定本地路面照片，省略时读取 `--library` 下的 `assets/clean_asphalt.jpg`。

## 关键帧改材质

把下列 `pbr` 对象放入视频关键帧。需要连续插值时，在首尾关键帧填写相同的材质名和参数名。

```json
{"pbr":{"Enamel":{"gain":1.1,"tint":[1,0.94,0.88],"roughness_mul":0.8}}}
```

支持 `gain`、三通道 `tint`、`roughness_mul`、`metallic_mul` 和 `normal_scale`，取值范围 0 到 100。仅更新已绑定材质的系数，默认值为 1。贴图来源、投影和表面处理在一次渲染中保持固定。
