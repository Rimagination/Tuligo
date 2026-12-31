# 更新日志 · Changelog

[简体中文首页](README.md) · [English home](README.en.md) · [首发前的开发历程 / Development history](docs/history.md)

公开版本从 `0.1.0` 开始。Git 标签使用 `v` 前缀，安装包、命令行和插件使用相同的数字版本号。

## Unreleased

## 0.3.0

2027-01-01

### AI 调用与核验

- 新增[跨 Agent 的技能包与更新器](docs/guides/agent.md#auto-update)。显式启用后每天同步 GitHub 正式版，下载后校验 SHA-256，检测到个人修改时保留本地文件。引擎和 Python SDK 单独升级。
- [原生 AI 调用指南](docs/guides/agent.md) 增加按任务查询的 `guide`、只读 MCP 工具 `tuligo_guide` 和可选的 `--brief` JSON 回执。覆盖参数建模、编辑、装配、人物、城市、材质、动画、EXR 后期和渲染诊断。独立人像程序单独标明适用范围。
- 建模、绑定、城区、渲染和批处理等 8 条命令支持 `--check`。用原参数在 CPU 上预检，无需创建输出。渲染预检给出计划帧数和像素采样量。
- **升级注意**　显式启用装配核验时，待复查的场景会在渲染前停下，CLI 返回 2。MCP 的核验未通过或需复查时返回 `isError: true`，保留结构化证据。调用方应读取 `structuredContent`。没有尺寸规则时 `geometry_passed` 仍为 null。

### 建模与编辑

- [城市建模](docs/guides/native-geo.md)支持离线 OSM 和高程、道路平滑、分级树木、立面开口和街道材质。默认导出单个 GLB，可改选 Cesium 3D Tiles。直接出图支持复用城市模型。
- [网格编辑](docs/guides/native-edit.md)支持常驻会话、局部选择、修改器、撤销和重做。[网格处理](docs/guides/native-mesh.md)支持修补与多级简化。[烘焙](docs/guides/native-bake.md)支持正交投影、UV 图集、内嵌 PBR、程序材质和缓存复用。
- 新增[参数化人体与手指动作](docs/guides/native-human.md)、树木和曲面融合示例，以及[同机位五种视图](examples/six/modes.md)。独立人像工具随源码提供，专用参考基模需另备。

### 渲染与性能

- 新增线性 EXR、离线显影、性能采集和对比诊断。多机位与批处理可复用同一工作进程。
- 修复生成材质时 Vulkan 启动日志混入标准输出的问题，保证程序能直接解析 `--json` 和 `--brief` 回执。

- Waterframe 连续渲染多个机位或动画时，上一帧的降噪和 PNG 输出可与下一帧的 Vulkan 光追并行。自适应采样在回读时直接统计样本数，省去两份整帧临时数据。
- 原生命令行和 Python SDK 的 CPU 预览会跳过细长三角形两侧的空白区域。普通视图并行计算画面与阴影，阴影图只保存深度，2048 × 2048 时可少用 48 MiB 内存。
- Waterframe 支持 HDR 环境光、矩形面光源、相机移轴和 GLB 内嵌贴图。新增[幕墙镀膜、浅水折射与吸收、薄叶透光](docs/guides/native-materials.md)，可通过 `microcontrast` 调节降噪后的局部对比度。
- 静态场景可在初始化 Vulkan 时并行准备网格，并分批上传和构建加速结构。`studio` 的 `views` 可让多个机位复用场景，`trace` 和 `studio` 可用 `--stream-glb` 省去模型工作副本。
- 中英文首页的中意清华环境节能楼案例换用 Waterframe 渲染的南立面、中庭水池与北入口视图。

## 0.2.1

2026-12-31

- 新增 [Tuligo Native](docs/guides/native.md) 独立命令行预览版。Windows x64 便携包内含台灯示例，可在 CPU 上从参数生成 GLB、核对尺寸和预览造型，无需 Python 或 Blender。旧项目仍可使用 `tuligo` SDK，新入口是 `tuligo-native`。
- 支持有机曲面、贴附与融合、[多通道 PBR 贴图](docs/guides/native-materials.md)和[固定机位的多视角拟合](docs/guides/native-fit.md)。可将部分参考图留作独立检查。
- 新增[角色绑定与动画 GLB 交换](docs/guides/native-rig.md)、[平地步态和鞋底检查](docs/guides/native-gait.md)。`example --walk` 提供可编辑工程。
- 支持 Waterframe 光追、[独立 OIDN 降噪](docs/guides/oidn-standalone.md)、纸张双面印刷和风场跟拍。`film` 支持[多镜头试拍、调色、转场和音轨合成](docs/guides/native-assembly.md)，`--picture-from` 可复用画面改声音。MP4 合成依赖 FFmpeg 和 ffprobe。
- 更新 Codex 和 Qoder 插件指引。`tuligo-native mcp` 提供六个处理内联数据的工具，覆盖模型、镜头、时间轴、剪辑计划、绑定和步态检查。

## 0.2.0

2026-12-30

- 发布[《上海外滩十二号》汇丰银行宣传片](https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4)，中英文首页加入实片节选。

- Tuligo 插件按观看目标组织创作和局部改稿。新增 `tuligo direct`，区分逐镜审查与依据核验，并保留既有项目的验收约定。
- 新增[声画节奏表](src/tuligo/references/storyboard.md)，支持预留阅读时间、抽取相机姿态和比较两版改动范围。预演不执行渲染或自动验收。
- 支持世界坐标运镜和复用未变视图，扩展薄片受力、步态、水面反光与调色工具。详见[制作复盘](docs/guides/visual-production.md)。

## 0.1.0.1

2026-12-23

- 创意建模在适合时主动展示摄影光影过程预览，并保留中性检查图；预览不替代正式验收。
- 新增景观彩平、三维场地试验及水彩预览，支持树木、人物和局部构图。
- 新增 `tuligo softbody`，用原生 XPBD 计算局部按压、引导褶皱与回弹，并导出逐帧网格和位移测量。光追支持按材质启用体内随机行走式次表面散射。
- 新增原生 `fusion`，按实体的有符号距离生成一体外皮，支持局部圆角、连续着色、共享边与顶点检查。导出的区域标记可用于校形。

- 为 `model` 和生产计划的 `assembly` 增加有机截面、椭球、镜像、曲面附着和导出后接触检查。
- 有机截面支持三次 B 样条和圆滑收口。光追读取有机网格的平滑法线，构件交界支持局部法线混合与内嵌渐变材质。
- 新增 `tuligo organic`，按固定机位、局部轮廓、地标和遮挡自动校形，可选多视角光追与曝光比较。见[使用指南](src/tuligo/references/organic.md)。

Public releases start at `0.1.0`. Only Git tags carry the `v` prefix.

## 0.1.0

### 首次公开版本

- **从需求开始**。Codex 和 Qoder 插件逐项询问尚未确定的选择。精确建模记录来源、尺寸与容差，创意建模保留文字或草图中的关键特征。模型等级、画面风格与 Q1–Q4 渲染质量可分别选择。
- **建模与复核**。使用 Python 或 CLI 读取 JSON 配方，生成分件 GLB。按规则检查尺寸和间距，用参考图校形，保留每轮实测与修订结果。
- **渲染与改稿**。Rust 和 Vulkan 支持参数曲面、材质生成、局部形变与路径追踪。固定拓扑的连续修改可以复用场景，批处理支持断点续跑。
- **分级交付**。分别核验模型、静帧与视频。缺少要求的证据或终审时，`deliver` 不生成正式交付包。
- **随附示例**。用 [台灯](examples/README.md#table-lamp) 在 CPU 上验证四项尺寸规则，用 [花盆和沙发](examples/README.md#native-runtime) 了解原生建模与产品摄影。另附[首发前的性能实测](docs/benchmarks/README.md)。

### Initial public version

- **Plan a project** in Codex or Qoder. Choose precision or creative modeling, then specify modeling detail, art direction and render quality separately.
- **Build and inspect** named GLB parts from JSON with Python or the CLI. Check measurements, fit reference views and keep a record of revisions.
- **Render and revise** with Rust and Vulkan. Generate surfaces and materials, deform geometry, reuse a fixed-topology scene and resume batch renders.
- **Review deliverables** separately for models, stills and video. Required evidence and final reviews must be present before `deliver` can package the work.
- **Try the examples** with a [CPU-only lamp](examples/README.md#table-lamp) or the [native planter and sofa recipes](examples/README.md#native-runtime). The [benchmark results](docs/benchmarks/README.md) predate the first public version.
