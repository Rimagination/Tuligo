# Tuligo 有机曲面与参考图校形

单张设定图做 L1–L3 角色或玩偶时，先用 `tuligo guide character` 的四视图流程。需要局部拟合才运行 `tuligo organic plan.json study --character --json`。下文的常规多轮搜索适用于有独立依据的精确校形。

适用于角色、软体、弯曲肢体和需要跟随母体的表面装饰。几何与投影使用 Tuligo 自带的 Python、NumPy 和 Pillow 路径。只有 `--render` 需要原有的 Vulkan 光追运行环境。全程本地计算。

## 从可编辑的配方开始

将下面的例子保存为 `shape.json`。坐标单位为米，Z 向上。使用 `tuligo model shape.json study.glb --json` 即可单独建模，或将同一文件登记在生产计划的 `assembly` 字段。每个输出使用新路径。

```json
{
  "metres_per_unit": 1,
  "materials": {
    "Skin": {"color":[0.76,0.38,0.025]},
    "Iris": {"color":[0.12,0.32,0.06],"roughness":0.32}
  },
  "parts": [
    {"name":"Body","kind":"organic","material":"Skin",
     "params":{"profile":"bspline","sections":[[0,0,0,0,0],[0,0,0.18,0.29,0.28],[0,0,0.46,0.32,0.31],[0,-0.02,0.75,0.21,0.22],[0,-0.02,0.91,0,0]]}},
    {"name":"EyeL","kind":"oval","material":"Iris","params":{"radii":[0.045,0.045,0.025]},
     "attach":{"parent":"Body","uv":[0.09,0.74],"offset_m":-0.006}},
    {"name":"EyeR","kind":"mirror","material":"Iris","params":{"of":"EyeL","axis":"x"}},
    {"name":"Mark","kind":"patch","material":"Marble","params":{"span_uv":[0.28,0.27],"thickness_m":0.006},
     "attach":{"parent":"Body","uv":[0,0.42]}}
  ],
  "contacts":[["EyeR","Body"]]
}
```

- `organic` 逐个输入 [x,y,z,横向半径,纵向半径] 截面，按三次 Hermite 曲线插值。内部半径须为正。两端可用双零半径收尖，或保留平盖。默认沿 Z 轴上升。弯曲扫掠设 `axis:"path"`，用 `width` 指定初始横向向量，避免平行于轴。固定方向可用 XYZ 三元组。半径超过局部弯曲半径时可能折叠，检查转角和内侧。
- `oval` 使用三个正半径。`organic` 和 `oval` 可按绝对 `origin` 放置，或用 `attach` 定位。截面周向 `segments` 默认为 48，相邻截面间的 `steps` 默认为 6。椭球和贴片沿纬向使用 4 倍 steps。单个对象的采样预算为 25 万点。
- `attach` 指向前面已生成的曲面。u 为环绕圈数，从截面的负纵向朝正横向增长，允许跨接缝。v 为归一化截面序号，必须在 (0,1) 内。按三角形重心坐标求点，局部 X 沿环向、Z 沿外法线。负 `offset_m` 向内嵌。指定 `frame:"world"` 保持原方向。`pin` 是子件局部的定位点，默认原点。`rotation_deg` 绕局部 Z 旋转。
- `patch` 在父曲面上生成闭合椭圆贴片。`span_uv` 是完整宽高，不能触及两极，厚度分配在表面内外两侧。贴片只需 parent 和 uv。
- `mirror` 按 `axis`（x、y、z）和 `plane_m`（默认 0）镜像较早的构件。源构件变化时镜像同步更新。`ground_m` 可用于扫掠或椭球，附着后平移至指定支撑面，随后复测接触。
- 所有 attach 自动加入接触检查。其余要求明确列入 contacts，包括镜像件。以导出后重读的三角面相交为依据，脱离或完全埋入都会报错。相交不说明嵌入深度合适，也不意味着多个网格合并成一个壳体。需要一体打印时另行处理。

## 圆润的轮廓与接缝

对头顶、背部或四肢，可在 `organic` 的 `params` 中写入 `"profile":"bspline"`。均匀三次 B 样条至少需要三个控制截面。内部截面用来引导曲线，曲线通常不穿过它们。曲线两端保持原位置，双零半径端以平滑切线收口。原有的 `interpolate` 模式仍为默认值，适合必须穿过给定截面的任务。切换后要复核附着位置。光追默认读取 Tuligo 为有机网格写入的平滑法线。

在配方顶层设置 `"soft_joins":[{"parts":["Arm","Body"],"radius_m":0.04}]`，可让两件靠近的表面在 4 厘米内渐变混合光照法线。选用与网格间距相当或略大的半径，避免把另一侧细节抹平。每对构件都会加入接触检查。这一步保留原有顶点位置和独立网格，无法填补物理缝隙。

在有机构件的材质中加入 `"gradient":{"from_m":[0,0,0.2],"to_m":[0,0,0.07],"color":[0.12,0.05,0.01]}`，颜色会沿世界坐标中两点指定的方向，从原材质色平滑过渡到给定的线性 RGB。两端外保持端点色。渐变贴图随 GLB 保存。若材质名是 `Leg`，光追时在 `art` 里加上 `"pbr":{"Leg":{"asset":"glb:uv0"}}`。把渐变材质单独命名，避免其他部件共用同一渐变方向。

## 一体成型

在配方顶层加入 `fusion`，让选定的闭合表面共用一张有厚实体的外皮。下面的配方可直接用 `tuligo model` 构建。首次运行会通过本地 Cargo 离线构建 Tuligo 的 Rust 运行时。融合在 CPU 上运行，不需要 GPU。

```json
{
  "metres_per_unit":1,
  "materials":{"Skin":{"color":[0.92,0.38,0.04],"roughness":0.56}},
  "parts":[
    {"name":"Body","kind":"oval","material":"Skin","params":{"radii":[0.32,0.31,0.44]}},
    {"name":"Arm","kind":"oval","material":"Skin","origin":[0.28,0,0.06],
     "params":{"radii":[0.14,0.13,0.23]}}
  ],
  "contacts":[["Body","Arm"]],
  "fusion":{
    "parts":["Body","Arm"],"cell_m":0.01,"radius_m":0.025,
    "joints":{"Arm":{"radius_m":0.09,"center_m":[0.26,0,0.20],"reach_m":0.27}},
    "tint":{"color":[0.10,0.045,0.01],
            "weights":{"Arm":{"from_m":[0,0,0.03],"to_m":[0,0,-0.16]}}}
  }
}
```

1. 按 `parts` 顺序融合。首件提供节点名和基础材质。其余成员保留在配方和导出文件的来源标记中。眼睛、嘴和需要独立编辑或活动的部分可以留在列表之外。已列入融合的部件请移出 `soft_joins`。
2. `cell_m` 是采样间距。先用较粗的网格校形，再细化指缝和趾尖。建议让要保留的间隙至少跨过三个采样点。每次最多 128 个成员、200 万输入三角面和 3200 万采样点。融合会填掉封闭内腔，可能连上相邻的细小间隙。单个成员完全埋入、最终存在多个外壳或异常接缝会导致构建失败。
3. `radius_m` 控制圆角影响范围。可在 `joints` 中为后加入的成员单独指定半径。需要局部大圆角时，同时指定球心 `center_m` 和范围 `reach_m`，从半径一半到边缘平滑回落到全局值。可选的 `ground_m` 在一个采样间距内校正支撑面。
4. 可选的 `tint` 把首件颜色渐变到 `color`。每个区域的 `weights` 可取 0 到 1，或指定世界坐标 `from_m`、`to_m` 和可选的端点权重 `start`、`end`。第二种颜色用 `accent` 和 `accent_parts` 指定，适合腹部色斑。颜色沿实际网格邻接关系扩散，`passes` 默认为 6。光追示例使用 `"art":{"pbr":{"Skin":{"asset":"glb:uv0"}}}`。首件材质单独命名，不叠加 `gradient`。
5. 检查模型回执的 `fusion`。重读导出文件后，确认单个闭合外壳、朝向、每条边的两个邻面和每个顶点的单一环邻域。融合成员之间的指定接触必须有共享边，外部附件仍按三角面接触验证。校形按 `_TULIGO_PART` 还原分区并检查实物投影和遮挡。UV 地标仍按源曲面定位。融合会改变几何，每次试调都需要重建。细网格建议只做最后几轮。

## 从参考图优化

1. 先运行 `tuligo reference input.png ref --origin concept --json`。复杂背景优先用 `--mask` 传等尺寸白色前景蒙版。核对 ref/check.png 中的腿间、孔洞、足底和投影。独立确认相机、比例和参考来源。单张图的不可见部分只能推定。
2. 下面的 plan.json 说明 400×400 图片、正面机位的写法。目标点与偏差限值仅为示例，按真实参考设置。路径相对计划文件。每个有独立依据的机位占一个 views 条目。
3. 运行 `tuligo organic plan.json rev1 --rounds 3 --render --spp 64 --json`。无 GPU 可去掉 --render，此时仅进行几何反馈。保留 rev1/recipe.json 作为 assembly 输入。重新建模使用 `tuligo model rev1/recipe.json adjusted.glb --json`。

```json
{
  "recipe":"shape.json",
  "views":[{
    "reference":"ref",
    "shot":{"eye_m":[0,-2.4,0.45],"target_m":[0,0,0.45],"lens_mm":72},
    "min_iou":0.9,
    "foreground":[[200,200]], "background":[[10,10]],
    "landmarks":[{"part":"EyeL","xy":[240,95],"tol_px":6}],
    "visible":[{"part":"Body","xy":[200,105]}],
    "regions":[{"id":"head","box_xyxy":[80,20,320,145],"min_iou":0.85}]
  }],
  "adjust":[
    {"part":"Body","path":["params","sections",2,3],"min":0.28,"max":0.36,"step":0.02},
    {"part":"EyeL","path":["attach","uv",0],"min":0.06,"max":0.12,"step":0.01}
  ],
  "orbit":[-90,0,90,180],
  "art":{"exposure":0.89},
  "exposures":[0.74,1.02]
}
```

`foreground` 和 `background` 同时测试参考蒙版与投影。`landmarks` 用三维包围盒中心的投影，指定 uv 后改用表面点。`visible` 在像素中心发射射线，核对最先命中的部件。锁定机位后仅试调允许的几何参数，每轮步长减半。已通过的约束不得丢失，跨视图有得有失时须消除失败项、保持退步视图全部达标且总损失下降。审阅 history.json 中的试探、拒绝、采纳和 GLB 重读结果。

启用渲染时，exposures 逐项实测参考前景内的 RGB 平均绝对误差，保留各视图都未退步且总误差更低的曝光。比较板和局部图位于 view-N，补充角度在 orbit.png，仅供观察。检查轮廓、遮挡、穿插、材质和视线。退出码 2 表示存在未通过的检查。任何退出码均不代表已完成分级验收。

## 按压、褶皱与回弹

运行 `tuligo softbody loads.json motion` 或 `tuligo.api.softbody(plan, folder)`。输入为已烘焙变换、顶点焊接且法向朝外的闭合单网格节点。用 `fusion` 导出的外皮可保留色块、UV、切线和部件标记。场景路径相对计划文件解析。坐标为 Z 向上，长度单位为米。

以下示例适用于原点处、半径 0.15 米的球形外皮。换模型时把探针和折线移至自己的表面。

```json
{
  "scene": "skin.glb", "part": "skin",
  "steps": 102, "frames": [12, 28, 102],
  "physics": {"dt_s": 0.008333333333333333, "iterations": 6},
  "loads": [
    {"type":"fold", "from_m":[-0.04,-0.15,0], "to_m":[0.04,-0.15,0],
     "inward":[0,1,0], "width_m":0.015, "depth_m":0.006, "pinch":0.2,
     "influence_m":0.06, "keys":[[0,0],[8,1]]},
    {"type":"press", "point_m":[0,0,0.15], "direction":[0,0,-1],
     "radius_m":0.05, "depth_m":0.012, "influence_m":0.09,
     "keys":[[0,0],[12,0],[24,1],[28,1],[36,0]]}
  ]
}
```

- `keys` 从第 0 步开始，在相邻的步号和载荷比例之间线性插值。比例在 0 到 1 之间，末值保持。总步数 1 到 2400，输出帧按步号严格递增。
- `press` 沿给定方向移动球形压头，比例归零后移开压头。`fold` 沿线段设置柔性约束，两侧向中线收拢，两端平滑衰减。`pinch` 控制收拢量，`stiffness_n_m3` 默认 700000。折痕位置由使用者指定。
- `influence_m` 决定可动区域，边缘逐渐固定。请让影响区覆盖压头接触面和周围隆起。无连接的区域分别保持体积。建议让褶皱宽度跨过多个网格单元。
- 顶层 `normal_passes` 默认 3，取值 0 到 12。它只平滑相邻顶点的法向变化，保留原有静态着色，顶点运动和位移测量不受影响。
- Rust 求解器用 XPBD 计算表面拉伸、跨边弯曲、体积约束和带阻尼的弹性支撑。默认面密度 `density_kg_m2` 为 7.5，支撑系数 `foundation_n_m3` 为 6200，阻尼率 `damping_s` 为 24，`stretch_n_m` 和 `bend_n_m` 分别为 22、1.2。每步迭代 1 到 32 次，默认 6 次。该模型用于局部形变预览，未模拟体内组织分层、全局自碰撞或实测力学性质。
- 查看 `frame-NNNN.glb` 和 `softbody.json`。每帧 `inward_m` 依载荷顺序记录同一表面顶点相对初始位置的轴向位移，`volume_change` 是相对整体体积变化。复核最小面积比、原始与当前三角形法向点积和卸载残余位移。输出帧有三角形塌陷或相对原始法向旋转达到 90 度时停止输出。

用同一机位和灯光对比各帧。需要透光感时，在 [渲染配置](render.md) 中按材质指定 `subsurface`。

## 实现依据

按 [Infinigen](https://github.com/princeton-vl/infinigen) 的器官依赖关系、[Dust3D](https://dust3d.org/) 的截面控制、[Procedura](https://github.com/SpatiaOS/Procedura) 的连接检查、[PyTorch3D](https://pytorch3d.org/tutorials/fit_textured_mesh) 的重投影思路及 [VIGA](https://github.com/Fugtemypt123/VIGA) 的逐次反馈思路在 Tuligo 内独立实现。这里用有界数值搜索和光追实测，无需外部模型。
