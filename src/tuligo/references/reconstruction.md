# 参考图建模、几何检查与本地复核

要按实物或图纸交付复原模型，先看 `tuligo guide fidelity`。统一入口 reconstruct 会把下面的独立命令与可调参数、局部容差、证据和验收等级联系起来。需要分步诊断时用本页命令。

这些命令也适用于零部件、工业装配、产品、场地和建筑。按任务选用，输出使用新路径。只需从已有 GLB 出效果图时，直接跳至光追一节。所有步骤都可本地运行，无需外部模型评审。

## 先确定证据和机位

每个可见面单独建一个参考目录。保留原图，记录出处、裁切、遮挡、已知长度和相机依据。近景应有局部参考和对应模型子集。单张照片无法给出背面、绝对尺寸或遮挡处的确定形状。不要把拟合值反填成测绘依据。

```text
tuligo reference front.jpg front-ref --mask foreground.png --source "catalog sheet 4" --json
tuligo reference side.jpg side-ref --polygon outline.json --shot side-camera.json --json
```

白色为主体，黑色为背景，蒙版尺寸与按 EXIF 方向展开后的照片相同。也可提供主体轮廓顶点的 JSON 数组，如 [[20,10],[90,10],[90,80],[20,80]]，像素原点在左上方，X 向右，Y 向下。需要保留孔洞或分离构件时用蒙版。省略两者时先尝试透明通道，再用边缘像素的颜色中位数估计背景，--threshold 默认 40。反光、投影或复杂背景可能导致分割有误。先打开 check.png，必要时用独立蒙版另建参考目录。不可用候选模型生成自身的验收蒙版。

profile.json 保留前景面积、半开外框、各可见扫描行左右界和相对宽度，以及宽度二阶差分较大的行。由此识别变截面、收分、转折和相对比例。像素变化也可能来自透视或遮挡。把关键高度、直径、间距及依据单独记录在项目规则中，多视图相互核对。reference.json 保留原始路径与摘要，后续比较需要原图。

## 通用构件

```powershell
tuligo model --example > assembly.json
tuligo model assembly.json assembly.glb --json
tuligo preview assembly.glb draft.png --width 800
```

示例是带弧形护栏的陈列台，按需求替换 parts。输入只读 JSON，使用米和 Z 向上。每个构件提供唯一 name、kind、material 和 params。可加 origin [x,y,z]、rotation_deg 绕 Z 轴旋转、source 和 state。默认 assumed，documented、derived、conflict 需给依据。materials 字典按名称定义 color 线性 RGB、roughness、metallic，范围均为 0 到 1。也可用 Marble、Masonry、WroughtIron、WornBronze、StandingSeam 等内置材料。

| kind | params 与局部坐标 |
| --- | --- |
| box | size 为宽深高，原点为底面中心 |
| column 或 cylinder | radius、height，可选 segments |
| beam | a、b 为两端 XYZ，width、可选 depth 为横截面尺寸 |
| loft | sections 按高度递增，统一用 [z,r] 或 [z,x,y,rx,ry]，可设 segments、subdivisions、caps |
| sweep | path 为三维点列，radius 为管半径，可设 segments、subdivisions、caps，适合管线、边饰、线状纹样 |
| surface | grid 为按行排列的 XYZ 控制点网格，subdivisions 控制双向插值，法向按列方向叉乘行方向 |
| relief | heights 为 0 到 1 的二维高度矩阵，size 为宽高，depth 为最大起伏，plane 为 xy 或 xz，分别朝 +Z 和 −Y 凸起 |
| railing | radius、spacing、height，起止角 start_deg、end_deg，post_width、rail_radius 和高度比例 levels 可选。spacing 是米制弧长上限。多个独立弧段可留出开口 |

构件的 array 字段可用 {"count":6,"step":[2,0,0]} 线性重复，或 {"count":12,"radius":1.34,"start_deg":0,"span_deg":360} 等角重复。极坐标阵列局部 X 朝外，不重复终点。名称自动追加 _001 等序号。曲面与浮雕默认是开放面。三次插值可能越过控制点，曲线半径过小时扫掠可能自交，需检查截面和连接。Python 可用 tuligo.modeling.model(dict, path) 或在 arch_mesh.group 中直接调用同名 loft、sweep、surface、relief、railing 函数，参数首项为材料。使用独立进程或串行调用。

## 分清实测、验收范围与几何异常

```text
tuligo inspect assembly.glb rules.json measurements.json --quality --json
tuligo scan assembly.glb --report observations.json --json
tuligo inspect --schema radial
tuligo inspect --schema ring
```

示例规则只用于说明设计意图。正式验收先根据图纸、原始需求和关键构件列出检查范围，保留冲突，使用原始证据建立预期值。对草案约束可注明估计来源。

```json
{
  "metres_per_unit": 1,
  "coverage": [
    {"pattern":"Pin_.*","require":["ring"]},
    {"pattern":"Plinth","require":["radial","size"]}
  ],
  "rules": [
    {"id":"array","kind":"ring","pattern":"Pin_.*","center_xy_m":[0,0],"radius_m":1.34,"expected":12,"tol_m":0.002,"source":"demonstration design"},
    {"id":"base","kind":"size","mesh":"Plinth","xyz_m":[4,4,0.18],"tol_m":0.002,"source":"demonstration design"},
    {"id":"rim","kind":"radial","mesh":"Plinth","center_m":[0,0,0.1],"radius_m":2,"angles_deg":[0,45,90,135,180,225,270,315],"tol_m":0.002,"source":"demonstration design"}
  ]
}
```

ring 核对整圈包围盒中心的数量、半径、相邻弧长及首尾接缝。radial 在指定高度，从外向内发射水平射线量最大外半径，角度从 +X 向 +Y 递增。多层重复采样可查轮廓，门洞要按设计避开。针对非圆构件可用 ray、void、row、intersect、gap、coplanar 等。intersect 同时包含接触，因此先判断连接意图。

报告 summary.coverage 区分 geometry、identity_only、group_only、untested。几何测量含未通过的实测项，身份类包含计数、元数据、节点原点。多构件联合 grid 仅计组级检查。coverage.nodes 列出每个构件的规则、状态和来源分类。已测一个轴不代表整件已还原。来源分类取自节点自报。可选 coverage 数组按完整正则匹配，要求每个匹配构件都测到指定种类。无构件匹配或缺测时退出 2。规则本身的成功数与覆盖缺口分别报告。旧规则默认仅展示覆盖范围。

scan 提供复核线索。默认按每个节点三角形最大边的中位数乘 30 筛选长边，--max-edge 可改用项目指定的米制阈值。另查同位重复三角网格、三角面穿越、重叠区域双向射线命中、包围盒未连至基面的构件和同前缀编号的水平圆环间距。自动圆环识别至少需要五个构件，间距偏离中位数超过 25% 时提示。--ground 可指定基面，默认最低点。支撑近似、相交和编号分组可能漏报或误报，特别是开放壳、设计接头、开口和单节点内部。用 scan 定位后再按意图写精确规则。--budget 限制构件对检查工作量，耗尽会标明未完成并跳过悬空判断。--limit 仅限制终端显示。发现疑点或未完成时退出 2。

## 一步光追

```text
tuligo trace assembly.glb studio --preset studio --width 1920 --spp 64 --json
tuligo trace assembly.glb sunset --preset dusk --azimuth -65 --elevation 15 --lens 55 --ratio 0.5625 --json
tuligo trace assembly.glb prepared --shot camera.json --art look.json --prepare
tuligo render prepared --series beauty --rounds 1 --width 2560 --spp 128 --json
```

需要离线 Rust 工具链和 Vulkan KHR 光追设备。--prepare 只写新项目，保留输入 GLB 副本、相机、灯光和布景。自动取景按世界包围盒八角计算。相机方位从 +X 向 +Y，俯视时 elevation 为正。ratio 为高除以宽。支持 studio、daylight、dusk。自动添加的接影地面不写入模型，低于基面的机位会自动省略，也可用 --no-floor。光追使用引擎原有的基础色和材质绑定，复杂贴图、透明和顶点色需核对，必要时在 --art 指定 materials 或 pbr。细节见 guide render。

相机 JSON 例子如下。eye_m 与 target_m 决定相机方向，azimuth_deg 和 elevation_deg 在该文件中指定太阳。--shot 优先于自动相机，仅读取相机与太阳字段。

```json
{"eye_m":[3,-7,3],"target_m":[0,0,1],"sensor_mm":36,"lens_mm":48,"height_ratio":0.625,"azimuth_deg":-135,"elevation_deg":24}
```

## 固定机位对照与返工

```text
tuligo compare first.glb front-ref review1 --fit --azimuth -90 --elevation 3 --lens 65 --render --spp 32 --json
tuligo critique review1 observations.json decision1.json --json
tuligo compare revised.glb front-ref review2 --previous review1 --render --spp 32 --json
```

第一张有可靠机位时提供 --shot 或沿用 reference 的机位并省略 --fit。否则用 --fit 在指定朝向和焦距下平移相机拟合外框，尺度与机位仍需独立核实。默认使用自动取景。--previous 沿用上版机位、参考图和阈值，拒绝重拟合。光照与材质对照另行固定 --preset、--art 和采样。对比依赖相同坐标基准，不要单独缩放某一轴。多角度使用各自的参考目录和历史。

打开 comparison.png。橙色代表模型投影缺失，青色代表超出，浅灰为重合。comparison.json 记录轮廓交并比 IoU、相对上版变化、偏差集中的像素行段及复查建议。按整个活动场景的不透明三角面投影，适合外部视点，无法推断遮挡结构。--render 才会以参考尺寸光追，并记录前景的色彩、亮度与水平细节统计。大图先准备同比例参考副本。--min-iou 仅在有项目标准时提供，低于阈值退出 2。命令成功与视觉放行分开。

审阅者应查看原图和局部细节，将 notes.json 复制为 observations.json，保留 comparison_id。分别在 shape、structure、detail、materials、lighting 中填入 status 与 note。可用 pending、pass 或 revise。通过或返工均需写明具体观察，返工意见写清位置、症状、要改的内容和保留项。critique 核对对照图和渲染摘要，缺渲染、缺意见、阈值未达或有 revise 时退出 2 并列出待办。模型变化后重新生成对照并提交新观察。记录的判断来自审阅者，工具不会自动声称还原真实物体。局部检查完成后还需确认整体验收条件。
