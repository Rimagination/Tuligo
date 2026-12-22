# 可重跑的资料与场景检查

Python 3.11+，先安装 Tuligo CLI。Win 下用真实的程序路径和项目路径。检查数据不得由模型现有的坐标反写。来源复杂、含不可换算的字符时，保留原文，人工核对版面。审查失败和程序失败分开记录。

## 原始资料

```text
tuligo cad INPUT CAD_OUT --exe PATH_TO_DWG2DXF
tuligo math converted.docx arithmetic.json
```

前者使用 LibreDWG 和 ezdxf；输出新目录包含逐图日志、DXF、模型空间顶层文字（另查 INSERT 内属性和标注覆盖）及清单。读取实体、图层、图块变换和值，不能只看缩略图。转换时临时目录使用简单文件名，外部参照必须另行核实。通过两个独立实物尺寸确定坐标变换；不能只靠 INSUNITS。无法证明原始 DWG 与 DXF 无损等价时注明范围。

后者接受普通文本或 DOCX。原件为 DOC 时在临时目录转为 DOCX，并转 PDF 核实关键数字。程序只处理部分无变量数值等式，用十进制运算、最后一位半个单位判舍入。不能处理公式图片、科学记数、内嵌对象、变量、换算和上下文。different 是需复核的差异，不能自动判定设计错误。结果更正和设计依据分开，禁止替换原件。打印的错误结果可能来自上游错抄。对设计参数冲突列冲突双方及不同选择对设计的影响。

## 固定与复验

建模前以 `tuligo layout layout.json plan-review.json` 检查布局。最小格式为 datum_m、units、links 和可选的矩形 site_wh。单元按 id、class、x、y、w、h、source、state、note 记录，x 与 y 取中心。bottom、water、top 使用统一的绝对高程。连接记录 from、to、medium、direction、ports，分组可用通配符，只有 mode 明确标记 gravity 才检查水面抬升。脚本查缺失 ID、场界、标高顺序、矩形包围框重叠与连接端点存在性。它不判断泵扬程、弯头或曲面净距。

独立位置复核可用 `tuligo controls selection.json source.dxf extra.json`。按原图确定正交坐标变换（仅平移和等比例换算），选择一条圆或两条相对边的句柄，实测中心不从 layout 读取。示例：

```json
{"origin":[0,0],"metres_per_cad_unit":0.001,"tol_m":0.02,"features":[{"id":"location-01","mesh":"tank.wall","handles":["A22","A25"]}]}
```

控制值必须在生成场景前独立选取。若多种取边方式结果不同，追查原 CAD 断口、标注覆盖和图纸版次。保留首次结果及裁决理由。对独立复测单列比较，不能混算主测试的提升率。

```text
tuligo audit freeze checks.json contract.lock.json INPUT/A.dwg INPUT/notes.doc
tuligo audit run checks.json contract.lock.json r1.glb r1.json --inputs INPUT
tuligo audit run checks.json contract.lock.json r2.glb r2.json --inputs INPUT
tuligo audit compare checks.json contract.lock.json r1.json r2.json delta.json
```

在生成场景前执行 freeze。参数最后逐个传所有原始文件的路径。输入同目录才传 --inputs。封存只提供一致性校验，不证明形成时间和来源正确性。run 会在独立进程重开场景，脚本报未通过时先看 JSON；没有报告说明执行失败。compare 强制同规则、同帧，分别列恢复、退化、未解决与持续吻合。只复验单独新增规则时，不计入原轮次的恢复率。返回码 2 表示报告仍有未通过项，也可能是命令格式错误，检查实际报告。

使用 tuligo inspect 的基本语法见 engineering.md。除 size、row、void、surface 外，支持以下 kind。都要填写 id 与 source。长度单位为米；每条数值测试应给 tol_m。

|类型|字段|独立核验范围|
|---|---|---|
|position|mesh, xyz_m, anchor 为 center、min 或 max|世界轴包围盒锚点，可将单轴设为 null|
|level|mesh, z_m, face 为 top 或 bottom|场景局部基准的上下缘|
|count|pattern, expected|按正则完整匹配场景网格名；实例集合另计|
|gap|a, b, axis, gap_m|两网格在指定世界轴的有向间隙，B 最小减 A 最大|
|ports|a, b, distance_m|两个不同物体原点之间的空间距离；需实际建立端口锚点|
|intersect|a, b, expected 为布尔值|经求值的两网格是否有面片相交。相切与完全包含需另行判断。|
|ray|mesh, start_m, end_m, expected 为布尔值|有限线段与网格表面的首次交点，适合抽样检查孔口、遮挡或外壁。|
|prism|pairs 如 [["water","floor"]]、target_m3、tol_m3、flat_verified=true|仅限核实的水平水面、平底等深池、单层无重叠水面三角网。实测顶面投影面积和至最高底板顶的垂距，累加毛容积，偏差列入待核。|
|metadata|mesh, expect 可选字典|检查 aec_id、aec_class、aec_source、aec_state 的存在及指定值，语义真实性另核|

相交、共轴、连通和流量守恒是不同问题。端点距离不能证明管网拓扑及水力正确。元数据、尺寸和艺术质量分别统计。执行或修正失败时，不通过降低容差、重命名规避测试、隐藏几何或改动证据获取通过。

**工艺量反算**。按总量、组、单池、单格的层级揣摩原文，回查书中的需求量与模型反算量。先核实分组数量、内外壁口径、边坡和工况。比较上限时给出宽松的包络值，不能把毛容积当成有效容积。公式对象需另看原版面，文字扫描不含这部分。发现数量级冲突，保留图上构件和不同解释，列出影响，不为凑够指标擅改图纸。

**几何接触复核**。长条面的质心不能代表管端位置。多支管合并在同一网格时，按独立端面或连接标记逐支检查。先从成品实测截面中心和方向，向目标表面发有限射线，再核对末段的相交面与所在分支。不能只凭全网格有一次接触判定所有支管已接上。若首轮算法漏报，保存原始报告，用新增方法复测两版并说明判据变化。检查外梯应同时测水面、墙身、压顶和内构件，实际检查应随项目构造变化。
