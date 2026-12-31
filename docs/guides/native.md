# Tuligo Native 开发预览

`tuligo-native` 从 JSON 生成 GLB，负责检查、镜头、运动、材质、Waterframe 渲染、调色和剪辑计划。建模、试拍和多镜头出片都可在没有 Python 和 Blender 的机器上运行。光追使用 Vulkan KHR 和内置 SPIR-V 着色器。输出 PNG 不需要编码器，合成 MP4 要另备 FFmpeg 和 ffprobe。降噪库可选。`tuligo` 属于另行安装的 Python SDK。

## 用一份可编辑的示例启动

Windows 在仓库根目录运行 `.\scripts\build-native.ps1 -Install`。需要 Rust、Cargo 和链接器。添加 `-Offline` 会要求本地已缓存依赖。脚本把程序和说明放在 `dist/native`，加 `-Install` 时另将程序复制到 Cargo 的 bin 目录。其他系统可用 `cargo build --release --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml --bin waterframe --target-dir build/native`，下文用 `build/native/release/waterframe` 的实际路径替换 `tuligo-native`。目前实测平台为 Windows x64。

```powershell
tuligo-native doctor --json
tuligo-native example lamp-project.json
tuligo-native timeline lamp-project.json poses.json --json
tuligo-native studio lamp-project.json study-01 --study --width 384 --spp 4 --json
tuligo-native studio lamp-project.json take-01 --json
```

`doctor` 列出编译进程序的能力，不初始化 GPU。前 3 条只用 CPU。后 2 条需要支持 Vulkan KHR 光追的显卡和驱动。示例是 24 fps、48 帧的灯具装配，包含主体、材质、摄影棚灯光、两条尺寸规则、节奏表和关键帧。改写示例的内容就能换题材。只做静帧时删除 `video` 和 `beats`，可在顶层提供 `width`、`height`、`spp` 和 `shot`。省略机位会按包围盒取景。

`--study` 仅输出节奏表抽到的帧，包括切点两侧、动作命中点及其邻帧。`manifest.json` 的 `sampled_frames` 按文件顺序记录原始帧号，运动模糊仍使用原时间轴的前一帧。试拍后检查主体占比、遮挡、运动方向和细节，再按需要提高采样。`--width` 单独覆盖动画宽度时按原宽高比缩放。需要无声 H.264 时在完整渲染命令上加 `--mp4`，需要 PATH 中的 FFmpeg 和偶数宽高，不能与 `--study` 同用。节奏表中的声音描述供导演核对，本程序不生成配乐。

每个任务使用新目录，避免覆盖之前的成果。`Plant.glb` 保存装配基准，`inspection.json` 检查这个基准，`project.json` 保存原始输入。`frames/000000.png` 起为 16 位 PNG，帧旁有机位、节点变化和耗时。`manifest.json` 在整段成功后写入。`metrics.resident_frames` 是复用场景的帧数，`post_only_frames` 是直接用线性像素显影的帧数，两者有重叠。`elapsed_s` 包括生成模型、检查、加载、渲染和指定的编码步骤，不包括编译。

## 制作多镜头宣传片

```powershell
tuligo-native example bird.json --film
tuligo-native film bird.json --plan --json
tuligo-native film bird.json study-bird --study --width 384 --spp 4 --json
tuligo-native film bird.json take-bird --json
```

示例不读外部资产。四个镜头共渲染 192 帧，叠化扣掉 24 帧，得到 7 秒无声的 `take-bird/film.mp4`。`--plan` 只计算时间线，未探测媒体，也没有生成模型。`--study` 按镜头和全片节奏表抽帧，查看 `shot-001/frames` 等目录。完整合成前程序检查外部素材。`verified` 是编码和时间线检查结果，画面、声音及其配合仍要实际审看。

1. `scenes` 按名字保存场景，每个场景使用内联 `model` 或本地 `glb`，可附 `rules`、`floor` 和 `art`。`art` 可内联，也可以指向本地 JSON。材质文件内的相对路径从该文件所在目录解析。
2. `clips` 中用 `scene` 引用场景，`keyframes` 的帧号从 0 重新计算，最后一帧决定镜头时长。用 `art.clay=true` 试白模。逐镜头的 `art` 覆盖场景中的同名设置。`grade` 支持调色，例如 `{"warm":0.16,"cool":0.08,"reveal_frames":[6,24]}` 从第 6 帧开始展示前后差异，到第 24 帧完全应用。省略 `reveal_frames` 即为整镜调色。
3. 在 `audio` 上安排已获授权的本地声音。`beats` 的帧号以扣除转场重叠后的成片为准。改声音时保留画面参数，用 `tuligo-native film mix.json take-mix --picture-from take-bird` 复制已核验的视频码流。若原来在命令行指定了画幅或采样，重混时使用相同值。锁画复用的是已有 MP4，不重新读取模型或贴图。

详见[材质和贴图](native-materials.md)与[转场、音轨和锁画](native-assembly.md)。

## 有机造型和随风运动

`bird.json` 中的 `scenes.bird.model` 展示如何把有机曲面和硬表面构件混用。`organic.params.sections` 每行给出中心 XYZ 和两个半径，单位米。用 `profile="bspline"` 平滑截面，用 `axis="path"` 沿弯曲路径扫掠。`oval` 建椭球，`patch` 通过 `attach.parent` 和 `attach.uv` 贴合父曲面，`mirror` 镜像已有部件。`contacts` 以部件名对检查表面接触。`soft_joins` 混合接缝法线，`fusion` 按 `parts`、`cell_m` 和 `radius_m` 合并封闭实体，两者不能同时作用于同一接缝。材质 `gradient` 可生成随模型保存的渐变纹理。

```powershell
tuligo-native example wind.json --paper
tuligo-native studio wind.json study-wind --study --json
tuligo-native studio wind.json take-wind --mp4 --json
```

- 给内联模型的单个 `surface` 网格配置 `video.sheets.部件名`，多镜头文件中改放在 `clips[i].sheets`。网格在世界坐标中给出，不能再附加节点变换或阵列。`wind` 以帧号和每秒米数的三维向量插值，`wind_modes` 在运动中的顶点位置采样。`velocity_mps` 是初速度，`follow_s` 是机位和注视点跟随网格中心的平滑时间，0 表示即时跟随，省略时保持原机位。
- 求解器在抽帧前计算拉伸、剪切、弯曲、气动阻力和地面摩擦。`stall_angle_deg` 启用近似失速响应。`pins` 为细分后按行编号的固定点，`row_bend` 和 `column_bend` 可调整折痕。`floor` 是碰撞面高度，需与可见桌面相符。每镜最多 16 张网格，所有网格的顶点数乘帧数合计不超过 200 万。当前入口不处理网格间碰撞、自碰撞或任意场景碰撞。
- 把 `params.duplex` 设为正反两个 `[左,上,右,下]` 归一化矩形，例如 `[[0,0,0.6,1],[0.6,0,1,1]]`。用 `projection="uv0"` 读取同一张双面图集。反面会自动翻转横坐标，法线与正面相反。`thickness_m` 默认 0.0001 米。两面共用一张物理网格，几何厚度不改变纸的面密度。

## 人物、动作与参考图

```powershell
tuligo-native example Walk.json --walk
tuligo-native gait Walk.json Contacts.json --json
tuligo-native rig Walk.json Bound --frame 18 --json
tuligo-native studio Walk.json WalkStudy --study --width 480 --spp 4 --json
tuligo-native studio Walk.json Arcade --mp4 --json
```

`--walk` 是可编辑的风格化步行示例。`Bound/Rig.glb` 保留骨架、蒙皮和动作，`Bound/Pose.glb` 可直接检查或渲染。`studio` 和 `film` 也能从动画 GLB 回放不同帧段及速度。请按[绑定指南](native-rig.md)核对中性姿态、权重和变形后的鞋底，再按[步态指南](native-gait.md)设计步幅、步频和落脚时刻。

有固定机位参考图时，用 `tuligo-native fit Fit.json Fit01 --json` 做[轮廓拟合](native-fit.md)。只搜索声明的参数，保存每个视角的对照图和改后配方。训练视角与留出视角分别报告。`fit` 处理可编辑的静止配方，不直接估计骨架、服装纹理或时间动作。

## 验证运行环境

在 Windows 上运行 `.\scripts\test-native.ps1`，用单独的程序副本和仅含 Windows 目录的 PATH 检查建模及剪辑计划。加 `-Gpu` 会试拍有机曲面、材质和纸张，另将台灯试拍与完整序列的对应帧比较，检查场景和线性像素的复用。测试产物位于仓库的 `build` 目录。

## 拆开使用

```powershell
tuligo-native model examples/lamp/model.json lamp.glb --json
tuligo-native inspect lamp.glb examples/lamp/rules.json audit.json --json
tuligo-native preview lamp.glb proof.png --samples 2 --json
tuligo-native trace lamp.glb still-01 --shot examples/lamp/shot.json --art examples/lamp/art.json --width 640 --spp 64 --json
```

- `model` 用米和 Z 向上坐标建模，输出 glTF 2.0 的 Y 向上 GLB。支持 `box, column, cylinder, beam, loft, sweep, railing, surface, relief`、直线或环形阵列和基础 PBR 因子。材料名、节点名、来源和假设状态保留在 GLB。材质颜色为线性 RGB。
- `inspect` 支持静态三角网格、单个内嵌缓冲区，以及 `size, position, level, gap, ports, count, ring, row, metadata, surface`。选择器支持字面名称和末尾 `.*`。无规则时只给清单，`geometry_passed` 为 null。无法测量的项不计为通过。工程级证据、覆盖率和最终交付仍走原验收流程。
- `preview` 用 CPU 正交投影快速看形体和不透明材质因子，可用 `--style watercolor`。外部贴图、透明和复杂材质需要另行审查。`trace` 使用透视机位和路径追踪。8 次采样的高光可能有噪点，可提高 `--spp` 或按同目录 `oidn-standalone.md` 加载独立 OIDN。程序只接受操作者从命令行显式提供的绝对 DLL 路径。
- `direct --timeline beats.json [--previous old.json] [--video video.json]` 检查时长、阅读时间、声画改稿范围和试拍点。`timeline video.json` 计算逐帧姿态。`animate model.glb video.json new-dir` 使用已有模型。视频文件可为 `video` 本身或含该字段的对象。所有关键帧统一用轨道角度或世界机位。支持 `linear`、`smooth`、`cut`、`{"ease":[0.3,0.5]}`，世界机位支持拉焦、横滚和 `shutter_deg`。
- 节点的 `offset_m`、`rotation_deg`、`scale` 是相对基准的三元组。运动前后提供相同节点及通道。`look` 可动曝光、对比度等显影参数和太阳光强等灯光参数。保持单次会话内的拓扑、贴图和太阳方向固定。程序复用 Waterframe 的加速结构与设备缓存。无法处理的变化会返回错误，不会后台切到 Python、Cycles 或其他渲染器。

## 给 AI 工具接入

CLI 的 JSON 输入文件可换成 `-` 从 stdin 读取。`--json` 在 stdout 返回一个带 `schema, command, version, ok, result, error` 的对象。退出码 0 代表命令完成，1 代表输入、设备或执行错误，2 代表尺寸或节奏需要复核。检查 `result`，技术检查不代替人工审片。不要向原生程序直接传 SDK 的整套生产计划。

MCP 客户端可将 `command` 设为 `tuligo-native` 的绝对路径，`args` 设为 `["mcp"]`。使用 stdio，支持 `initialize`、`ping`、`tools/list` 和 `tools/call`。六个工具只计算内联 JSON，不读写用户指定的文件，不启动渲染进程。

| 工具 | 参数 | 返回 |
|---|---|---|
| `tuligo_model` | `model` 和可选 `rules` | 内存建模后的节点、包围盒、三角形数及检查结果 |
| `tuligo_direct` | `beats` 和可选 `previous`、`video` | 节奏表、阻碍项、试拍点 |
| `tuligo_timeline` | `video` | 帧数、首尾姿态 |
| `tuligo_film_plan` | `plan` | 多镜头画面区间、转场、音轨与节奏检查 |
| `tuligo_gait` | `plan` 含 `fps`、`frames` 和 `gait` | 逐帧接触检查、步幅和关节误差 |
| `tuligo_rig` | `project` 含内联 `model`、`rig` 和 `video` | 绑定统计和已配置的鞋底检查 |

保存文件或调用 GPU 时使用本地 CLI。只打开可信项目。旧项目中的专用 Python 脚本、研究资料整理、面部表情系统、完整工程依据验收和发布包流程仍需单独处理。原生入口可直接使用兼容配方、受支持的 GLB 和已备好的本地音频，不会执行项目中的 Python 代码或自动作曲。
