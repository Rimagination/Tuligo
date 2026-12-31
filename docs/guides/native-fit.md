# 用固定机位校准模型轮廓

`tuligo-native fit` 用 CPU 将可编辑配方生成的三角面投影到参考图上，逐项调整你指定的几何参数。相机、前景遮罩和验收区域在搜索期间保持固定。结果包括可继续编辑的配方、GLB 和每个视角的对照图。整个过程不需要 Python、Blender 或显卡。

先确认相机位置、焦距、参照尺度与取景一致。单张正视图通常约束不了前后厚度。建议补一张侧视图，有条件时留出第三个方向专门验收。轮廓吻合只能证明给定机位下的外形接近，无法验证隐藏结构、真实尺寸或材质。

## 最小计划

准备一张白色主体、黑色背景的正面遮罩 `front.png`，和下面的 `fit.json` 放在一起。示例镜头朝向原点，拟合一个椭球的横向半径。换用自己的素材时，请同步调整机位、初始模型和参数范围。

```json
{
  "recipe": {
    "metres_per_unit": 1,
    "parts": [
      {
        "name": "Body",
        "kind": "oval",
        "material": "Marble",
        "params": {"radii": [0.45, 0.6, 0.6]}
      }
    ]
  },
  "views": [
    {
      "name": "front",
      "mask": "front.png",
      "shot": {"eye_m": [0,-4,0], "target_m": [0,0,0], "lens_mm": 36, "sensor_mm": 36},
      "min_iou": 0.95
    }
  ],
  "adjust": [
    {"part": "Body", "path": ["params","radii",0], "min": 0.3, "max": 0.8, "step": 0.15}
  ],
  "rounds": 6,
  "max_trials": 48
}
```

```powershell
tuligo-native fit fit.json study-01 --json
tuligo-native preview study-01/model.glb proof-01.png --width 720
```

输出目录必须是新路径。计划内的路径以计划文件所在目录为基准。`recipe` 也可直接写成 `"seed.json"`，支持 `model` 命令接受的原生几何配方。`shot` 可以指向本地相机 JSON。只做诊断时将 `rounds` 设为 0 或省略 `adjust`。

## 先看对照图，再读分数

打开 `view-1.png`，从左到右是参考遮罩、调整前、调整后。灰白是重合部分，蓝色表示模型缺失，珊瑚色表示模型多出。图上百分比是交并比（IoU），即相交前景像素数除以合并前景像素数。计分使用原始像素，展示图会按尺寸缩放。

- `report.json` 按视图列出锁定机位、参考文件 SHA-256、前后 IoU、缺失与多余像素、裁切和失败项。`training` 和 `holdout` 分别给出参与搜索与仅用于验收的平均值。`delta_iou` 为后值减前值。
- `history.json` 记录双向试调、参数改动、拒绝原因及停止条件。每个参数按给定步长尝试，受上下界限制。无改进时只把该参数步长减半。训练视图里任何一张的 IoU 下降、损失上升或出现新的失败项都会否决候选。完全错开时，先用前景重心距离寻找靠近方向。
- `initial.glb` 是起点，`recipe.json` 和 `model.glb` 是选定结果。程序从即将交付的 JSON 重建 GLB，复测训练视角，核对选中时的分数。原配方和参考文件不改动。
- 达不到指定阈值、出现零重合或投影出框时，CLI 保留对照并返回状态码 2，`review_required` 为真。输入或建模错误返回 1。即使全部检查通过，仍要自行审看未约束视角。程序始终返回 `delivery_allowed: false`。

## 多视角与局部验收

在 `views` 中增加视角即可参与联合优化。下面这项只在选定模型后验收，不能参与挑选参数。

```json
{
  "name": "left-check",
  "image": "left.png",
  "mode": "alpha",
  "shot": {"eye_m": [-4,0,0], "target_m": [0,0,0], "lens_mm": 36, "sensor_mm": 36},
  "holdout": true,
  "min_iou": 0.93
}
```

每个视角在 `mask`、`image`、`reference` 中只选一项。图像支持 PNG 和 JPEG，先按显示方向保存像素，程序不应用 EXIF 旋转。`threshold` 为 1 至 255 的整数，默认 128。

| 输入或模式 | 前景定义 |
| --- | --- |
| `mask` 默认 `light` | 亮度达到阈值 |
| `dark` | 亮度低于阈值 |
| `alpha` | 透明通道达到阈值 |
| `border` | 至少一个颜色通道偏离图像边缘中位色达到阈值 |
| `image` 或文件型 `reference` 默认 `auto` | 存在低于阈值的透明像素时按透明通道分割，否则按边缘色分割 |
| 目录型 `reference` | 读取旧版 `reference.json` 和 `mask.png`，核对遮罩哈希与尺寸，沿用已登记的相机。无需读原照片 |

复杂背景、投影、反光或半透明物体建议提供人工核对过的遮罩。投影按不透明三角形计算，忽略材料、阴影和后期。使用米制、Z 向上的透视相机。默认 `lens_mm` 为 52，`sensor_mm` 为 36，`roll_deg` 为 0。可选 `height_ratio` 须匹配图像高宽比。相机不能垂直俯仰或使用运动模糊。

需要检查小部件或局部开口时，可把以下字段放入单个视图。示例坐标假设图像为 192 × 192 像素。原点在左上，坐标向右、向下递增。

```json
{
  "foreground": [[96,96]],
  "background": [[2,2]],
  "landmarks": [{"part":"Body","xy":[96,96],"tol_px":1}],
  "visible": [{"part":"Body","xy":[96,96]}],
  "regions": [
    {"id":"right","box_xyxy":[104,84,150,108],"edge":"right","max_error_px":2}
  ]
}
```

`foreground` 和 `background` 检查整数像素。标注与参考遮罩冲突时会直接报错。`landmarks` 比较导出节点世界包围盒中心的投影和目标位置。`visible` 按透视深度检查像素中心最前面的节点。合并后的构件请使用导出节点名。此版本不提供曲面 UV 地标或融合区域内部的子件可见性。

`regions` 的 `box_xyxy` 包含左上边界，排除右下边界。每块区域可指定 `min_iou`、`max_mismatch_px` 或 `edge` 与 `max_error_px`。`edge` 支持 `left`、`right`、`top`、`bottom`。逐行或逐列从指定边界寻找首个前景像素。仅一侧有前景的扫描线计为不匹配。

## 参数范围与计算量

`adjust` 的 `part` 对应唯一构件名。`path` 从 `params`、`origin`、`rotation_deg`、`array` 或 `attach` 开始，数组下标从 0 起。可调半径、位置、截面控制点或依附坐标等已有连续数值。初值须落在 `min` 和 `max` 内。`count`、`segments`、`steps`、`subdivisions` 等离散参数保持固定。可选顶层 `rules` 接受原生 `inspect` 的规则对象或 JSON 文件，初始模型必须通过，后续违反规则的候选不会被采用。提供规则时会输出 `measurements.json`。

支持 1 至 16 个视角，至少一个参与搜索。图像每边 2 至 8192 像素，总计不超过 2400 万像素。最多 64 个可调字段，默认 6 轮、最多 32 轮。默认最多尝试 512 次，可用 `max_trials` 指定 1 至 1024。每个候选都经过完整几何构建。先用少量字段和中等分辨率校形，实体融合宜先用较粗的网格。每次更换遮罩、机位或分辨率后，重新建立基准再比较。
