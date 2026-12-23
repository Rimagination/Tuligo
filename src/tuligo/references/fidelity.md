# 从参考资料到复原验收

用单张图做 L1–L3 卡通角色或玩偶时，先按 `tuligo guide character` 看四视图并修正造型，再用同一份 GLB 按这里的要求验收。明确的精度要求和独立多视图约束继续按原流程处理。

建筑、设备、家具和产品等静态三维对象共用这条流程。已有几何只需出图时可以直接 trace。草稿随时可用 model 或 preview 查看。实物复原以独立证据和预先声明的标准判断，光追曝光、运行时长和文件合规都不能证明还原程度。

## 1. 先读资料，再确定构型

```powershell
tuligo reference front.jpg front-ref --mask front-mask.png --shot front-camera.json --source "样品 A，正面，原片 1"
tuligo reference side.jpg side-ref --mask side-mask.png --shot side-camera.json --source "样品 A，侧面，原片 2"
tuligo reconstruct --example > plan.json
# 依据项目资料替换示例的全部数值、路径、分析、规则和取样位置
tuligo reconstruct plan.json --check --target final --json
```

打开原图和每个目录里的 check.png，确认对象、年代或版本、视角、镜头畸变、遮挡、内部孔洞和分割边界。保留原图和取证记录。候选模型的投影不能用来制作自己的验收蒙版。照片无法打开时先补找可用来源，仍缺证据时说明哪一步受阻。参考资料的真实性和图像内容需要人或查看过原图的智能体核实。

plan.json 里的路径相对该文件解析。命令行的模型、输出和 --previous 路径相对当前工作目录解析。下面各项均在读取候选前检查。

- analysis.proportions 记录主要比例和位置依据。assembly 说明构件层次、连接、连续面和预留空隙。profiles 描述特征截面和关键转折。scale_basis 记录独立长度基准及来源。limits 写明估计项、被遮挡面和矛盾。单张轮廓不能确定绝对尺寸。
- views 每个视角给出唯一 id、reference 目录、mask_review、camera_basis、正数 min_iou 和非空 regions。按项目要求设置阈值。机位使用 reference 的 --shot，或在视图中用 shot 指向相机文件。相机格式见 guide reconstruction。只有估计机位时可用独立 compare --fit 试取景，核对多个地标后保存机位并说明不确定性。
- contract 可以直接嵌入 inspect 规则对象，也可填相对路径。用 metres_per_unit 1，列出 rules 和 coverage。至少声明尺寸及结构关系，关键构件要有几何测量要求。用 count 检查数量，用 coverage 捕获按名称完全缺失的构件。全量规则见 inspect --schema。对单一实体也可用截面填充、孔位通畅度或接触面作结构检查。
- adjust 仅用于 JSON 配方。写成数值字段列表，指定构件、路径、允许范围和初始步长。实测锁定值不要加入。没有可调参数时可以省略。

通过预检会返回 planned 和各视图轮廓比例、转折行、局部填充率及剖面坐标。缺证据、缺构型推导或缺关键检查时返回 blocked 和待补项，跳过建模和渲染。新版本目录里的 analysis.json 留存复核依据。预检无法判断一段来源说明的真伪。以独立图纸、照片原件或测量记录为准。

## 2. 查缺件、通孔和局部曲线

```powershell
tuligo inspect --example grid
tuligo inspect scene.glb rules.json measurements.json --json
tuligo compare scene.glb front-ref front-v1 --regions regions.json --min-iou 0.96 --json
```

grid 从 origin_m 开始，以 u_m 和 v_m 两条完整跨度划分 cells 指定的列数和行数，从每个格心沿 depth_m 发出有限线段。三条向量需线性无关，坐标为工程 XYZ 米制。pattern 对网格节点名作整串正则匹配，命中任一匹配网格即算有表面。expected 为 true 查缺面，false 查通孔。min_fraction 默认为 1，最多 4096 格。找不到指定网格时记为未测。报告中的 failed_cells 是从 0 开始的 [列,行]。

例如，设备外壳可分别测板面与螺孔。支架可以测焊接面是否接触，再沿轴向测通道是否被封。限制匹配对象和射线深度，避免远处背景面掩盖漏件。线段应从表面外侧开始，采样只能证明是否穿过三角面，不能证明厚度、封闭性或采样间隙内没有缺陷。多节点联合采样单独统计，不能代替逐件核尺。

regions.json 是与计划中单个视图的 regions 相同的数组。示例坐标仅演示格式。

```json
[
  {"id":"rim","box_xyxy":[90,40,220,105],"edge":"top","max_error_px":2},
  {"id":"slot","box_xyxy":[120,125,160,170],"max_mismatch_px":5},
  {"id":"bracket","box_xyxy":[25,140,90,215],"min_iou":0.94}
]
```

像素原点在左上，右边界和下边界不包含在框内。横向扫描用 left 或 right，纵向扫描用 top 或 bottom。每条扫描线从指定边开始找第一个前景像素。只有一边存在前景时该线不匹配，另一侧坐标记 -1。框要覆盖可见轮廓，内部轮廓可从开口内侧向边缘扫描。要控制完整曲线，可分段布置多个区域。max_mismatch_px 限制缺失与多出像素的总和，适合纯空或实心区域。min_iou 限制局部交并比。所有已声明条件都要满足。

看 comparison.png 和 region-N.png 的橙色缺失与青色多余部分。comparison.json 给出最大误差、平均误差、最差位置和对照坐标。整体轮廓合格也会因局部失败而要求返工。投影按不透明三角网格计算，内部被挡结构需另加几何检查。

## 3. 用固定机位调整几何

```powershell
tuligo reconstruct plan.json baseline --recipe assembly.json --rounds 0 --json
tuligo reconstruct plan.json rev1 --recipe assembly.json --previous baseline --rounds 12 --target final --preset daylight --spp 96 --json
# 使用自有建模器时，每次调整后重新导出 GLB
tuligo reconstruct plan.json rev2 --scene revised.glb --previous rev1 --target final --json
```

例如调整一个放样截面的半径和一个零件的安装高度，可在计划中写入以下 adjust 数组。

```json
[
  {"part":"Body","path":["params","sections",3,1],"min":0.15,"max":0.28,"step":0.01},
  {"part":"Base","path":["origin",2],"min":0.0,"max":0.04,"step":0.002}
]
```

路径以构件为起点，数组下标从 0 开始。允许 params、origin、rotation_deg、array 中的连续数值。只用数据，不执行脚本或任意表达式。每轮逐个变量试探正负两个方向，重建 GLB，重新测量所有视角和规则。候选需保持已通过项，优先减少失败项，再降低综合偏差。偏差包含未满足的规则残差、各视图的整体轮廓误差、局部错位比例和归一化边缘偏差。整轮无改善会减半步长。默认最多 8 轮，达标即停。无法保证全局最优。

history.json 记录初始误差、试探、接受的修改和剩余问题，recipe.json 是选中的参数。缺少构件、结构选型错误和不可调的冲突需回到生成器处理。外部 GLB 只核验。不要靠移动相机、放宽阈值或提高采样数掩盖构型偏差。--previous 核对上版文件、原图、蒙版、机位和计划，另报整体重合度的变化。证据或标准有实质变更时新开系列并保留理由。

## 4. 分级验收和返工

| 阶段 | 依据 |
| --- | --- |
| draft 草稿 | 仍有尺寸、结构、覆盖、画框、整体或局部轮廓问题 |
| calibrated 构型校准 | 所声明几何规则和每个视图的整体、局部要求通过。单视角最高到此级 |
| detailed 细化模型 | 至少两张不同来源图像且观察方向不同，逐件几何已测，明确标记的推测和冲突已解决，格式与网格检查通过，装配扫描完整，疑点已处理 |
| final 终审通过 | 达到 detailed，当前模型的全部视角已有光追图，审阅者逐项看图并记录通过意见，证据一致 |

--target 默认 calibrated。指定 detailed 或 final 时按对应要求返回状态。目标为 final 且数值检查通过后生成各视角光追图，等待人工或智能体看图。--render 可单独生成诊断图，仍按实际达成的等级报告。需要更大的装配扫描工作量时调整 --budget。曝光调节结果不影响几何判定。

```powershell
Copy-Item rev1/observations.json observations.json
# 查看每个 view-N 的原图、comparison.png、region-N.png 和 trace/rounds/frame1.png 后填副本
tuligo accept rev1 observations.json decision.json --json
```

结构疑点来自 scan.json 和 quality.json。逐项核对接头、开放面和重合等原因。为每个视图的 shape、structure、detail、materials、lighting 和每个 finding 填写 status 与 note。pending 表示未审，pass 需写明具体观察，revise 需写位置、问题和改法。只验模型时可用 accept --target detailed 记录扫描疑点的处理。更改模型、原图、蒙版、机位、对照图或换用旧审阅表后不能沿用结论。修正后另建版本复测。

退出码 0 只表示本次制作阶段目标达成，2 表示仍需补证、返工或复核，1 表示执行错误。另按 `tuligo guide deliver` 核验等级并封装正式文件。终审只覆盖声明范围，观察意见由本地审阅者提供。命令不会将图片发送给外部服务。
