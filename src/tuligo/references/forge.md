# Rust 程序化建模与 GPU 贴图

## Vulkan 参数曲面

使用 `tuligo forge recipe.json NEW --gpu-mesh --verify --json` 让 CPU 生成控制参数，Vulkan 计算曲面顶点、法线、切线、UV 和索引。支持无 modifiers 的 turned、upholstery、welt 和 stitch。其他构件按原路径生成。检查 report.json 里实际使用 GPU 的构件名和顶点数。独立校验会重新建模，计时时单列。冷建模以 native.json 的顶层 total_s 为准，包含配方读取与校验、设备与材质、网格生成、回读、GLB 和材质说明写盘。geometry_s 只代表网格阶段。

## 构件形变与雕刻笔刷

在原生配方的构件内部设置 `modifiers` 数组，或者在生产计划中用 `modifiers.构件名` 设置。两处选其一。每层都要给出 op 和世界坐标 center_m，所有坐标使用米，Z 轴向上。按数组顺序处理 1 到 32 层，始终以原配方及本次绝对修改为准。平整面需要足够细分才能表达形变。多个软包和滚边要一起变形时，对每个关联构件施加同一组世界空间操作。环形糖霜自动继承母体的形变。

| op | 作用 | 专用字段 |
| --- | --- | --- |
| bend | 从指定端绕弧弯曲，保持中心线长度 | span_m、degrees（±360），可选 direction 为弯曲朝向角，origin 为 bottom、top、center_c 或 center_s |
| twist | 绕 Z 轴扭转 | span_m、degrees（±720） |
| taper | 顶端收窄或扩张 | span_m、strength（±0.95）、可选 curvature（0 至 10） |
| bulge | 中段鼓起或收腹 | span_m、strength（±0.95）、可选 curvature（0 至 10） |
| dab | 对球形区域做带衰减的局部推拉 | radius_m、offset_m 三向量、可选 falloff、focal_shift（±1） |

前四项取自 Grid4D 的几何算法，以 center_m 为中心，向上、下各延伸 span_m 的一半。dab 的位移长度须大于零且小于半径。Clide3D 衰减可用 smooth、flat、linear、sharp、sphere，或输入 2 至 16 对 [相对距离,权重]，从 [0,1] 到 [1,0]，距离严格递增。按压时保持 UV、更新法线和切线。局部翻转和退化三角形会阻止构建，仍需独立检查穿插、边缝与轮廓。详细输入示例用 `tuligo pipeline --json` 查看。

## 曲面、软包与织物

使用米和局部 Z 轴。新几何都接受 `center_m`、`material` 和可选的三轴 `tilt_deg`。先绕局部 X 旋转，再绕 Y、Z 旋转。

- `turned` 的 `profile_m` 每行给出半径、高度、槽深。截面逆时针闭合，半径始终大于槽深和偏摆之和。用 `flutes` 设周向槽数，在内壁和口沿将槽深渐减至零。`throw_m` 控制轻微偏摆。`lean_m=[dx,dy,0]` 让顶端相对底端水平偏移，保留平行切口，适用于外撇桌椅腿。`resolution` 为 32 至 2048 的四的倍数，每槽至少五段。
- `upholstery` 用 `size_m`、`corner_m`、`roll_m`、`crown_m` 定义包体尺寸、平面圆角、翻边半径和鼓度。`fold_m`、`phase` 控制褶皱，`tile_m` 是面料贴图边长。`press_m` 依次写局部 X、Y 和正面下陷量。形变收敛到翻边，适用于静态压合。
- `welt` 和 `stitch` 沿同一软包截面生成独立闭合实体，复用包体尺寸、旋转与褶皱参数。`face` 取 1 或 -1，`thread_m` 是半径。`stitches` 指定一圈的针数，按内缩后路径的弧长排针。
- GPU 材质 `finish` 可选 `plain`、`glaze`、`stoneware`、`linen`、`stripe`、`walnut`、`walnut_axial`。木框和车制木腿分别沿周向与轴向走纹。贴图随 GLB 嵌入。使用 `tuligo.engine.atelier.collection` 可取得完整的可编辑配方。

## 基础几何

基础几何包括平板、软垫和旋转容器。panel 接受 center_m、size_m 和 material。cushion 在此基础上增加 power 和 resolution。vessel 接受 center_m、material、resolution 和逆时针有序的 profile_m，每项是半径与高度，保留正半径的中心通孔，首尾自动闭合。后两种的 resolution 使用 4 的倍数。用 `tuligo produce --example tank`、`planter`、`sofa` 查看生产计划示例。流程见 `tuligo guide production`。

在需要可重复修改的环体、附着的包覆层或圆头杆件时使用 `tuligo forge`。助手负责把已确认的意图转换成配方。它输出带 UV0、法线、切线和内嵌 PBR 贴图的 GLB。所有长度使用米，Z 轴朝上。需要与 Tuligo 光追相同的 Vulkan 设备，本机开发版本使用 RTX。程序在同一进程里复用材质计算管线和工作缓冲区，PNG 编码与 GLB 写盘在 CPU 上执行。

```json
{
  "parts": {
    "Roll": {"type":"ring","center_m":[0,0,0.015],"major_m":0.034,"radius_m":0.020,"height_radius_m":0.015,"power":2.28,"material":"Bread"},
    "Glaze": {"type":"coat","on":"Roll","thickness_m":0.002,"drops":[[-110,4,65]],"material":"Berry"},
    "Rod": {"type":"capsule","from_m":[0,-0.034,0.0323],"to_m":[0.006,-0.034,0.0323],"radius_m":0.0012,"material":"Sugar"}
  },
  "materials": {
    "Bread":{"color":[0.77,0.43,0.18],"cells":16,"pores":0.6},
    "Berry":{"color":[0.82,0.12,0.29],"roughness":0.24,"relief":0.0009},
    "Sugar":{"color":[0.98,0.75,0.08],"size":[128,128]}
  },
  "edits":[
    {"parts":{"Rod":{"radius_m":0.0013}}},
    {"materials":{"Sugar":{"color":[0.94,0.85,0.71]}}},
    {}
  ]
}
```

运行 `tuligo forge recipe.json study --verify --json`。每个 edit 在原始配方上覆盖所列字段。要保留两次修改，就把两项都列入同一版。空对象回到原始参数。版本 0000 是原始配方，后面每版都有独立配方和模型。改变环体几何参数会连带重建附着的包覆层，改变环体细分数只影响环体网格。圆头杆是独立构件，移动底座后要复核它的位置。改变材质只重新烘焙被改的材质。每次仍然完整写出 GLB，缓存仅在本批次有效。

- `ring` 支持主半径、横纵截面半径、截面指数 `power` 和周期起伏 `wave_m`。
- `coat` 用 `on` 指定环体。起止角 `start_deg` 和 `end_deg` 沿截面从外侧向上转。每个 `drops` 项依次为方位角、角宽和向下延伸角，单位均为度。内表面略嵌入基底。需要单一实体时另做布尔合并。
- `capsule` 的起止点是两个半球的球心。可选 `segments` 依次指定环向与截面细分，圆头杆第二个值是每个半球的纬向细分。每项取 4 到 4096。当前批次对每版网格设有约四百万顶点的内存保护。
- 每个材质的 `color` 为 0 到 1 的 sRGB 三元组。可设置整数 `seed`、噪声频率 `cells`、明暗变化 `variation`、孔隙强度 `pores`、法线起伏 `relief`、金属度 `metallic` 和粗糙度 `roughness`。每张贴图 `size` 宽高可分别取 16 到 4096，单张最多 8 × 1024² 像素。每版总像素上限为 32 × 1024²，按材质尺寸计一次。程序自动生成颜色、金属粗糙度和切线空间法线三张贴图。

`--verify` 为每版启动独立进程重新生成 GLB 并对比完整文件。report.json 分别列出重建部件、烘焙材质和各阶段秒数，独立验证时间不计入原始批次。设备初始化、计算含回读、压缩、文件导出分列。GPU 计时包含工作提交与回读，不能当作纯着色器时间。

后续使用 `tuligo iterate study/model-0000.glb edits.json shots --art study/art.json --verify --json`。材质因子、摆位和后期可在同一会话中修改，配方变更产生的新 GLB 另开场景。参阅 `tuligo guide iterate`。重建一致只证明程序可重复。需复核造型、接触、真实比例、光照与设计图，并按原等级独立验收。
