# Tuligo 校形与复验

同一项目始终使用最初确认的建模目标。先按 `tuligo guide fidelity` 和 `tuligo guide deliver` 准备意图、各视角参考和检查方案。助手在对话里追问缺失的需求，自己编写下列控制文件。保留原始 GLB、图片和历史版本。

## 本地运行

```sh
tuligo diagnose initial.glb --image baseline.png --plan plan.json --controls repair.json --art daylight.json --report baseline.json --json
tuligo improve plan.json initial.glb rev01 --controls repair.json --art daylight.json --render --spp 1024 --rounds 6 --json
tuligo trace rev01/model.glb closeup --shot detail.json --art rev01/view-1/trace/art.json --width 1152 --feedback repair.json --spp 1024 --json
```

每个输出目录都要新建。完整扫描若达到运算预算，按日志增加 `--budget` 另开一版。相同证据的下一版用 `--previous rev01`。改变相机、证据或测量方案需要新序列，并记录原条件、新证据和可比范围。已经通过的要求继续保留。

## 控制文件示例

下列名称对应一个有石拱、铺地和正面参考的示例工程。操作限度要有依据。没有适用依据时省略相应字段，允许只诊断。

```json
{
  "geometry": [
    {"id":"arch-height","pattern":"Arch","view":"front","source":"正立面尺寸线给出约 2% 读图余量","op":"scale","axis":"z","pivot":0,"min":0.98,"max":1.02,"step":0.01}
  ],
  "supports": [
    {"part":"Arch","base":"Paving","max_gap_m":0.005,"points_xy":[[-1,0],[1,0]]}
  ],
  "detail": [
    {"pattern":"Arch","curved":true,"min_triangles":1200,"max_edge_m":0.45}
  ],
  "materials": {
    "Stone":{"source":"样品卡和石拱曲面小样","target":{"roughness":0.72,"smooth_deg":21}}
  },
  "render": {
    "attempts":3,"min_spp":96,"start_spp":256,"relative_error":0.045,"supersample":2,
    "max_residual_p95":3.5,"max_bright_fraction":0.00125,"max_clipped":0.012
  }
}
```

- `geometry` 仅支持静态 GLB 中具名、无旋转、无子级的独立根网格。正则匹配整个节点名。Tuligo 以 Z 为高。平移用 `shift`，上下限包含 0。缩放用 `scale`，给出轴向固定点，范围包含 1。每次按原相机和蒙版重投影，检查全部尺寸、轮廓、局部与支撑，不接受新增失败项。卡住后减半步长，再无改善就停止。导出后核对网格二进制内容并独立复测。复杂的雕塑、缺损和拓扑问题回建模器修正。
- `supports` 在 XY 测点沿竖直方向检查上件底与下件顶的正间隙。测不到面就拒绝。省略测点仅检查整件高度范围。嵌入和相交另看装配扫描。原始支撑失效须先修模。细分数、边长和法线仅帮助定位可疑部件，不能证明雕饰正确。
- `materials` 只写渲染配置，保留原 GLB。支持线性 RGB 的 `color`、`roughness`、`metallic`、`transmission`、`ior` 和共享顶点上的平滑角 `smooth_deg`。可用与 `target` 同级的 `"swatch":{"view":"front","box_xyxy":[40,30,50,40]}` 替代显式颜色。色块必须完整落在已登记的前景内，至少 9 像素，右下界不含。取中位色后由 sRGB 转线性。照明和色彩管理会影响结果，单色版画不能推断原色。
- 未加 `--render` 时，只有几何和细节条件达到最终渲染要求才自动出图。写实项目用该参数强制渲染所有登记视角以排查问题。单次 `trace --adaptive` 在原生光追中逐像素判断是否继续。多次 `trace --feedback` 只采用控制文件的 `render` 段，材质另用 `--art` 指定。每轮从头采样，最低采样数至少 16，`--spp` 是单轮每个内部像素的上限。2 倍超采样会将内部像素数提高到 4 倍。性能比较应包含失败尝试的总耗时。
- 亮度在 8 位显示空间度量。平缓区域中心与四邻均值之差的绝对值取第 95 百分位。高出四邻均值 12 级以上的占比用于定位白点，全图亮度至少 252 的占比用于检查高光。细纹、反光也会触发，需看同机位细节。区域不足时保留待核状态。再渲时增加采样、收紧误差或为溢出高光降低曝光。按超限项数及相对超限程度选优，保留所有尝试。停止原因、选中帧和超限项见 `trace/selection.json`。

## 分开核对池水和石池沿

同一节点既含水面又含石材时，可以在控制文件顶层添加下列禁穿条件。示例中的管身允许碰到水面，指定石料的三角面不得穿过管身。每个可调方案和导出后的模型都会复查。输入本身已有穿插时先用 `diagnose` 定位，修复原件或回到无碰撞的起点再运行校形。检查预算耗尽、找不到构件或材质时会拒绝该试调。此项只判断三角面穿过另一面的情况，不能证明实体间有足够净距。装配扫描仍覆盖整个节点。

```json
{
  "avoid_crossings": [
    {"part_pattern":"Pipe_.*","obstacle":"Pool","materials":["Stone","Coping"],"source":"喷管剖面及池内侧边界"}
  ]
}
```

同机位且曝光相同时，`selection.json` 中的 `change` 记录相邻轮次同一位置的亮点数、前一轮亮点复现比例和亮度差第 95 百分位。各轮样本可能相关，重复亮点仍有可能来自光追噪声。重复位置有助于定位细线、植被和强反射，不会免除任何超限项。`loop_elapsed_s` 记录从准备到选帧的耗时，`total_to_png_s` 仅累加每轮原生渲染写出时间。

## 复核和交付

`history.json` 保存调整与回退，`diagnosis.json` 记录修正前后、材质来源和选帧过程。每版重新运行装配扫描、图像对照和初次等级检查。`initial-decision.json`、`initial-check.json` 和返回码 2 提示仍有待审或不合格项。先检查命令结果中的错误字段，执行失败不能当作已完成复验。单次诊断、最优帧、几何合格都不授权交付。

在 `observations.json` 的副本逐项填写原图、局部、材质、光照、构件和用户目标的复核意见。明确区分史料与推定，不沿用旧结论。对 L4、L5、FILM 使用下列检查。

```sh
tuligo accept rev01 reviewed.json decision.json --target final --json
tuligo deliver rev01 reviewed.json --intent intent.json --model rev01/model.glb --check --json
```

未达标时按原因继续补证、修模和复测，禁止降级。只有按 `tuligo guide deliver` 对同一份数据成功正式打包，才可交付。
