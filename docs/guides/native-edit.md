# 通用网格编辑

同一个 Rust 文档可以接收本地命令、桌面操作和 MCP 请求。先用 [台灯方案](../../examples/edit/lamp.json) 试改模型，再看 [六个案例的实测](../benchmarks/native-edit-session.md)。

## 先试桌面版

在项目根目录运行。默认用内置台灯生成临时原件，载入五个修改器。也可传入自己的静态 GLB 和可选方案。

```powershell
python scripts/edit-session.py
python scripts/edit-session.py part.glb
python scripts/edit-session.py lamp.glb examples/edit/lamp.json
```

点选 `foot`，把 `factor` 改为 `[1.1,1.1,1]`，点击“应用节点”。点“撤销”可还原。切换节点会替换参数框中的草稿。新增节点先选图元，再改右侧 JSON。保存方案和导出 GLB 时选新文件名。默认示例的原件可用下方 `model` 命令重建。

桌面程序依赖 Python 3 和 Tk。它只负责显示和输入，使用原生进程做编辑。预览是固定角度的 CPU 基色图，不显示贴图。界面尚无鼠标选面、拖动手柄和自由视角。原生命令行与 MCP 可独立于 Python 运行。

## 一次执行或连续调参

```powershell
$exe = ".\dist\native\tuligo-native.exe"
& $exe model examples/lamp/model.json lamp.glb --json
& $exe edit lamp.glb examples/edit/lamp.json lamp-v1.glb --json
& $exe session lamp.glb examples/edit/lamp.json
```

启动会话后每行输入一条 JSON，每次收到一行响应。可按顺序试以下命令。首个版本号 1 来自载入台灯方案，无初始方案时为 0。

```jsonl
{"cmd":"list"}
{"cmd":"query","primitive":"Collar","audit":true}
{"cmd":"set","id":"raise","params":{"height_m":0.011},"if_revision":1}
{"cmd":"set","id":"shade","params":{"delta_m":[0,0,0.0115]}}
{"cmd":"undo"}
{"cmd":"redo"}
{"cmd":"preview","path":"lamp-preview.png"}
{"cmd":"save","path":"lamp-v2.json"}
{"cmd":"export","path":"lamp-v2.glb"}
```

- `state` 查版本、节点数、三角面数、可撤销和重做步数。`plan` 取完整方案。用 `replay` 和 `plan` 字段整体替换当前节点。保存的方案含 `schema`、源文件 SHA-256 和 `nodes`，重放必须配原件。源文件不变，撤销历史只保留在进程内。
- `apply` 用 `nodes` 数组追加一个批次。`set` 浅合并一个节点的参数，禁止改标识、类型和目标。`remove` 按 `id` 删除。批次失败时，模型、版本、撤销和重做记录保持不变。需要同步改变多个部件时，一次提交整套 `replay` 可合为一步。
- 同一图元上默认串联。`input` 可指定前面某个节点或原始输入 `base`。每个图元最后一个节点是导出结果。跨图元引用和前向引用会失败。可从 [甜甜圈方案](../../examples/edit/pastry.json) 看分支混合。
- 每次按节点内容和上游结果版本判断复用。响应中的 `rebuilt`、`cache_hits` 和 `changed_primitives` 分别为重算节点、复用数和结果被替换的图元。撤销后提交新修改会清空重做。历史最多 64 步，旧节点的网格数据预算 192 MiB，当前结果预算 384 MiB。每个文档最多 256 个修改器。

## 选区与修改器

`primitive` 可用图元序号或唯一的节点名、网格名。一个网格被多个场景节点引用时，修改会影响所有引用。坐标为网格局部空间，Z 向上，单位米。没有自动套用节点的世界矩阵。索引针对修改器输入，拓扑改变或导出后重新导入时请重新查询。重合坐标在单个图元内按 GLB 精度视作连通，保留 UV 和法线分缝的不同属性槽。彼此贴合的独立薄片也可能被一起选中。

```jsonl
{"cmd":"query","primitive":0,"select":{"ray":[[0,0,1],[0,0,-1]],"domain":"plane"}}
{"cmd":"apply","label":"split","nodes":[{"id":"cut","primitive":0,"op":"subdivide","select":{"faces":[2,3]}}]}
```

选区只能用一种条件。省略时选整个图元。`query` 返回所选数量、局部包围盒及每类前 64 个索引。加 `audit:true` 会检查整个图元的边界边和方向异常或非流形边。此检查无法排除自交。

| `select` 字段 | 选择方式 |
|---|---|
| `vertices`、`edges`、`faces` | 顶点号数组、端点对数组、面号数组，均从 0 开始 |
| `plane` | 从一个面号向相邻共面三角形扩展 |
| `normal` | 指定方向，可用 `angle_deg` 调整容差，默认 0.1° |
| `box` | 两个角点，`domain` 为 `face` 按面心或 `vertex` 按顶点 |
| `ray` | 起点和方向，最近命中后选 `vertex`、`edge`、`face` 或 `plane` |

| `op` | 参数与行为 |
|---|---|
| `move`、`scale` | `delta_m` 或正的三轴 `factor`，缩放可设 `pivot_m`，默认局部原点 |
| `brush` | `center_m`、`radius_m`、`delta_m`，在球内平滑衰减 |
| `smooth`、`inflate` | 邻域平滑用 `weight`，沿法线偏移用 `distance_m`。后者不会从单面生成壳体 |
| `subdivide`、`delete` | 对边或面插入中点并同步切分邻面，或删除部分面。删除可产生开口 |
| `extrude`、`bevel` | 对一致朝向的共面面组选用 `height_m` 挤出或 `width_m` 内缩倒角，倒角可另设高度 |
| `bore` | 两个端面匹配的凸直棱柱上开圆柱通孔。选端面，指定 `center_m`、`radius_m`、`segments`。孔达外壁或毛坯不合要求时拒绝 |
| `array` | 作用于整个图元，`count` 含原件。每步沿 `delta_m` 位移或围绕 `pivot_m` 竖轴转 `angle_deg`。输出实体副本 |
| `mix` | 当前输入和 `other` 指向的同拓扑结果按 `weight` 混合位置 |

## 与 AI 同时编辑

把 MCP 客户端配置为执行 Python，参数为脚本的绝对路径和 `--mcp`，可再加 GLB、方案的绝对路径。脚本将 stdio 请求和桌面操作排入同一个原生会话。无界面时可直接启动 `tuligo-native session MODEL.glb`。两个独立进程不会共享文档。

工具 `tuligo_edit` 的参数示例为 `{"command":{"cmd":"state"}}` 和 `{"command":{"cmd":"set","id":"foot","params":{"factor":[1.05,1.05,1]},"if_revision":1}}`。并发写入前先读版本，再传 `if_revision`。遇到版本过期时重新读方案。MCP 不能通过工具参数读写路径，只能取回方案。使用空白的 `tuligo-native mcp` 进程时，先传 `{"command":{"cmd":"open"},"model":...}`，其中 `model` 为内联建模对象。

## 适用范围

支持自包含、无扩展的静态三角网格 GLB，以及受支持的颜色、法线、切线和两套 UV。先编辑静态原件，再绑定或渲染。切分会插值 UV，新增侧壁按每段 0–1 映射，未做自动展开和排版。修改节点时复制受影响的图元，未改的节点共享数据。全量 GLB 编码、CPU 预览和拓扑改变后的渲染仍有整模成本。
