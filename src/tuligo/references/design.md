# 建筑方案局部改稿、多视角出图和视线检查

对已有、带尺度、按构件分开的静态 GLB 使用 `tuligo design`。用户说明要改的部位、保留项和观察位置，助手根据模型与原机位在后台构建计划。已有批注只用于定位。单张未标定图片不能给出可靠的米制尺寸。

```powershell
tuligo inspect building.glb --json
tuligo design study.json check-01 --json
tuligo design study.json compare-01 --render --width 1280 --spp 64 --json
```

默认执行 Rust CPU 计算、导出及独立 GLB 复测，首次编译需要离线 Cargo 依赖。`--render` 另用 Vulkan KHR 光追，所有版本共用同一运行程序并逐个核查图像回执。输出目录必须是新路径。用 Python 可调用 `tuligo.api.design(plan, folder, render=True)`。所列文件路径相对计划文件解析。

## 方案示例

下面的构件名与坐标仅用于说明格式。先按实际模型及设计要求替换。工程坐标 XYZ 单位米，Z 向上。

```json
{
  "scene": "building.glb",
  "locked": ["LowerFrame", "Core"],
  "tolerance_m": 0.0001,
  "variants": [
    {"id": "longer", "edits": [
      {"nodes": ["Frame","Panel"], "axis": "y", "edge": "min", "extend_m": 2, "align_to": "LowerFrame"},
      {"nodes": ["Sign"], "move_m": [0,0,0.3]}
    ]},
    {"id": "undo_sign", "from": "longer", "edits": [
      {"nodes": ["Sign"], "restore": "base"}
    ]}
  ],
  "width": 1200,
  "spp": 32,
  "views": {
    "overview": "overview.json",
    "street": {"shot": {"eye_m": [-20,-44,1.72], "target_m": [-21,-16.5,22.5], "lens_mm": 35, "height_ratio": 0.72}},
    "night": {"shot": "overview.json", "lighting": "night"}
  },
  "sights": {
    "center": {"view": "street", "target_m": [-21,-16.5,22.5]},
    "area": {"view": "street", "target_m": [-21,-16.5,22.5], "u_m": [14,0,0], "v_m": [0,0,4], "cols": 41, "rows": 19},
    "axis": {"eye_m": [0,-44,1.72], "target_m": [0,-7,3.5]}
  }
}
```

## 修改与版本

- `variants`、`views`、`sights` 可分别使用。建议用 `sha256` 锁定原件。相机、版本和查询 ID 使用英文字母、数字、下划线和短横线。模型内构件需要唯一名称。
- 基准版名为 `base`，每版默认从基准开始。用 `from` 继承任一已定义版本。`restore` 只恢复所选构件在指定版本里的变换。所有构件回到 base 后原始 GLB 字节也随之恢复。
- 可以编辑带独立网格的叶节点。支持普通平移、旋转、缩放表示的节点。矩阵节点、需要剪切变形的方向、重名构件、带子节点的父构件会拒绝修改。每版的操作同时以父版本为依据，各组不得重叠。锁定列表不能修改，对齐参照在当版也不能移动。
- `move_m` 为世界坐标位移。`edge` 表示组包围盒的活动边，另一边固定。`extend_m` 为外伸增量，负数表示缩回。`size_m` 为组目标跨度。两者二选一。`align_to` 采用参照构件同轴同侧的外缘，可单独使用，也可配合尺寸。差异超过 `tolerance_m` 时说明冲突并停止。容差默认 0.1 mm，允许范围 (0, 10] mm。
- 组内各节点共用一次轴向仿射变换。框架、板件、缝隙一起变化。若必须保持光伏组件规格、分格模数、连接细节或截面，请回到源几何重新排布。该操作不重建拓扑、不处理材质回退，不计算受力或判断构造可行性。

## 视线和多机位

- `view` 复用相机位置，按实际输出宽高、传感器宽度和焦距检查目标是否在画幅内。相机只负责框选，视线目标由查询的 `target_m` 单独指定。直接提供 `eye_m` 时只检查几何通视，不限制画幅。两种方式只能选一种。
- `target_m` 是单点或采样面中心。`u_m`、`v_m` 是沿列、行的完整跨度向量，原点在面中心。按格心采样，行优先，最多 4096 点。单行或单列省略对应向量。优先用实测资料定义目标面，假设面须说明位置。可见率按样点计数，不表示真实天空立体角或日照时数。
- Rust 在模型实际双面三角形上检查有限线段，跳过起终点各 0.01 mm 内的命中，记录首个遮挡构件、距离与坐标。共面掠射不计。默认玻璃、树木也遮挡。已确认需忽略的构件在查询中用 `ignore` 逐个列出。外部配景须并入模型。生成的展示地面不参与计算。
- `clear` 记录没有遮挡的点数，`visible` 还要求在指定画幅内。画幅外的点也独立计算遮挡。遮挡统计覆盖所有射线。机位支持室内、室外和鸟瞰的透视相机，沿用 `batch` 的 `shot`、`width`、`spp`、全局 `art` 和 `preset`。镜头可另选 `lighting: night` 使用冷暖远光的夜景示意。建筑内部与实际灯具须由模型提供，夜景不能代替照度分析。

## 复核与复现

查看 `review.html` 与 `design.json`。后者包含每版变换、实测外缘、独立复测误差、视线采样、相机、运行程序指纹和渲染回执。原件与新版分别保留，原几何二进制块及无关节点元数据必须一致。图像在同一版本的同一模型上出图，修改导致的反射、遮挡和阴影可以影响选区外像素。局部试验不继承原版验收结论。正式成果另按分级交付要求验收。

渲染出错时 CLI 返回 2，先查对应批次报告。可用 `tuligo batch compare-01/batch-base.json compare-01/render-base --resume --json` 按原锁定条件恢复批次。独立续跑产生新的批次报告，原设计复核记录保持不变。

工作区验证项目为 `outputs/tuligo-p0-sieeb/sieeb.json`。在项目根目录运行以下命令可复核这次开发实验。原模型、机位和美术设置均从旧工程读取，两个新增机位与 2 米外伸为实验假设。

```powershell
tuligo design outputs/tuligo-p0-sieeb/sieeb.json outputs/tuligo-p0-sieeb/new-run --render --json
python outputs/tuligo-p0-sieeb/crosscheck.py outputs/tuligo-p0-sieeb/new-run
```
