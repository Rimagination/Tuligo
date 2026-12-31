# 在 Tuligo Native 中使用 PBR 材质

`trace`、`animate`、`studio` 和 `film` 直接用 Rust 将贴图交给 Waterframe。材质槽按 GLB 完整材质名匹配，区分大小写。先确认材质名，再为每个槽选择 `generate`、`maps` 或 `asset` 中的一种来源。CPU 的 `preview` 展示基础材质系数和内建渐变，检查 PBR 纹理请用低采样的 `trace`。目前 AO 强度调制线性底色，也会影响直接光照。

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

使用 GLB 内嵌的三张贴图时直接设 `"asset":"glb:uv0"`。要求唯一命名的不透明材质、内嵌底色、金属粗糙度及法线图、重复采样和浮点 `TEXCOORD_0`，不读取外部 URI 或纹理变换。原生渐变和局部染色生成的 `tuligo_ramp` 材质会自动绑定，显式配置优先。`art.clay=true` 会跳过绑定。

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
