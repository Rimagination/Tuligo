# Tuligo Native 开发预览

参数化成年角色、手指关键帧和脚底接触的用法见[人物建模](native-human.md)。使用 `example --human` 获取带动画的完整项目。

直接编辑 GLB、选择点线面、保存修改器方案或让桌面和 AI 共用一个文档，请看[通用网格编辑](native-edit.md)与[六个非城市案例实测](../benchmarks/native-edit-session.md)。

使用本地 OSM 和 DEM 构建街区请看[城市建模与 Cesium 导出](native-geo.md)。`geo` 默认只生成一个 GLB，选择 `--format 3dtiles` 后只生成一个可供 Cesium 加载的瓦片集。

直接出街景图可用 `city PROJECT.json OUTPUT_DIR`。相机同时控制近景构件和 Vulkan 渲染。用 `--previous` 复用几何，配合 `--look late` 快速换光。详见[原生街景出图](native-geo.md#原生街景出图)。

`tuligo-native` 从 JSON 生成 GLB，负责检查、镜头、运动、材质、Waterframe 渲染、调色和剪辑计划。建模、试拍和多镜头出片都可在没有 Python 和 Blender 的机器上运行。光追使用 Vulkan KHR 和内置 SPIR-V 着色器。输出 PNG 不需要编码器，合成 MP4 要另备 FFmpeg 和 ffprobe。降噪库可选。`tuligo` 属于另行安装的 Python SDK。

对新工程先用 `guide TASK --json` 查询。带 `preflight_flag` 的命令可按原参数附加 `--check --brief` 做 CPU 预检。检查通过后去掉 `--check` 执行。输出路径、检查范围与复查状态见 [AI 调用指南](agent.md#先看工作量--cpu-preflight)。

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

## 五种静帧展示模式

从本地源码构建后，可用 `tuligo-native doctor --json` 查看 `result.display_modes`。对同一个静态工程或 GLB，用 `--mode all` 生成五种展示图。只需要其中一种时，将 `all` 换成表内的模式名。

```powershell
.\dist\native\tuligo-native.exe studio examples/tree/seasons.json tree-views --mode all --json
.\dist\native\tuligo-native.exe trace tree-views/Plant.glb tree-lines --mode wireframe --width 1280 --height 960 --json
```

| 模式名 | 适合检查的内容 | 渲染方式 |
| --- | --- | --- |
| `wireframe` 线框 | 三角面密度、边线、遮挡 | CPU 透视投影和深度测试。显示 GLB 三角边，包括四边形拆分后的对角线。 |
| `clay` 灰模 | 凹凸、接缝、阴影 | 统一中灰漫反射材质，关闭原材质贴图。 |
| `white` 白模 | 建筑体量、留空、轮廓 | 统一高反射率白色材质，配中性棚灯。 |
| `material` 材质 | 配色、纹理、金属度和粗糙度 | 保留材质绑定，默认读取 GLB 内嵌贴图，以固定棚灯代替场景光。 |
| `photorealistic` 写实 | 作品的最终光影 | 使用原工程的艺术设置和材质，取消旧的 `clay` 覆盖。效果取决于输入模型、材质和布光。 |

每个机位在输出根目录生成 `comparison-000000.png` 等横向对比图。各模式的原图位于 `<模式名>/frames/000000.png`，顺序与工程的 `views` 一致。单独选择一种模式时，原图直接位于 `frames/`。省略 `--mode` 继续使用原渲染流程。默认保存一份 `Plant.glb`，加 `--stream-glb` 可跳过这份副本。

四种着色模式需要 Vulkan 硬件光追。线框只显示模型几何，不模拟景深、透明裁剪或额外的背景与地面。`--mode` 只用于 `studio` 和 `trace` 的静态图，不与动画、绑定、调色序列或 `--bake` 同用。EXR 和 GPU 性能采集需要单选着色模式。

[查看六个模型、七组机位的展示对比](../../examples/six/modes.md)

## 跨项目复用 GPU

在 `list.json` 里按渲染顺序列出 1 至 64 个静态 studio 项目。路径相对清单解析，各项目的 GLB、材质和相机仍按自己的目录解析。允许重复项目。

```json
{"projects":["bird/project.json","frog/project.json","hall/project.json","bird/project.json"]}
```

```powershell
tuligo-native batch list.json take-01 --json
tuligo-native batch list.json take-02 --threads 8 --overlap --json
```

支持单张和 `views`，可混用模型配方与 GLB。视频、骨骼、节拍表和调色项目继续用 `studio`。批处理可统一设置 `--library` 和 `--no-floor`。输出目录必须是新目录，各项目按顺序写入 `000`、`001` 等子目录。输入检查失败或渲染出错会停止整批，保留已写文件，完整成功后才生成根目录的 `manifest.json`。

同一次调用只开一次 Vulkan 设备。切换项目时等待在途工作完成，释放上一个场景的贴图、加速结构、描述符和帧缓冲。设备上最多保留 8 组编译好的管线，按最近使用顺序淘汰。着色模式、次表面散射、推送常量大小或描述符布局不兼容时重新编译。多项目清单中最多 64 张贴图的场景共用相同容量，空槽重复绑定当前场景第一张图，超过 64 张按实际数量匹配。进程结束即释放缓存。

渲染进程的 Rayon 线程数默认取可用逻辑核数与 16 的较小值。显式 `--threads 1..256` 优先于 `RAYON_NUM_THREADS`，同样适用于 `trace`、`studio`、`animate` 和 `film`。

`studio` 和 `animate` 连续渲染多帧时，换机位后可在上一帧降噪、显色和写 PNG 的同时启动下一帧的 Vulkan 光追。两组回读缓冲区轮换使用。需要复用上一帧的线性图像或切换分辨率和采样数时，会先等上一帧完成。单张 `trace` 和交互式 SDK 仍按帧同步执行。`batch` 默认同步，传入 `--overlap` 可启用同一调度方式。

最多保留一个待完成的后处理任务。按每像素 64 字节估算额外开销，超过 320 MiB 回到同步执行。采样顺序、降噪和输出精度保持不变。并行处理可能增加单帧延迟，比较整段耗时请看 `elapsed_s`。

CPU 后处理在同一个 Rayon 线程池内完成。每个任务独占降噪、Bloom、RGB16 和 PNG 分条编码工作区，项目切换前取回工作区并丢弃上一帧的线性图像。工作区在任务结束时超过 96 MiB 就释放。此限制只约束跨帧保留量，执行中的大图仍需要足够的内存。深度、法线、反照率和辐射图依次复用一个不超过 16 MiB 的 Vulkan 暂存块，切换项目时释放。

根清单的 `elapsed_s` 统计整批耗时。项目的 `metrics.device_reused`、`program_hits` 和 `program_misses` 记录设备复用和管线查询。沿用同一场景描述符的帧由帧日志 `reuse.pipeline_reused` 标明，不重复计入管线查询。常驻帧统计排除项目首帧和仅调色的帧。`resident_cpu_and_png` 包含降噪、显色、编码和写盘，`resident_render` 统计从帧开始到 PNG 完成的延迟。重叠时各帧 `to_png_s` 之和会重复计算并行时间。

## 离线渲染性能诊断

`diagnose` 直接分析本地记录，不启动 Vulkan、不读模型或 PNG，也不需要重新渲染。可以传入带有 `manifest.json` 和逐帧 JSON 的单项目目录、`batch` 根目录，或第七阶段基准工具导出的 `frames.json` 所在目录。

```powershell
tuligo-native diagnose take-01
tuligo-native diagnose take-02 --baseline take-01 --format html --out comparison.html
tuligo-native diagnose take-02 --threshold-ms 200 --json
tuligo-native diagnose take-02 --format json --out metrics.json
tuligo-native diagnose outputs/pbr7 --run batch --baseline outputs/pbr7 --baseline-run studio --format markdown --out comparison.md
```

默认在终端输出 Markdown。用 `--format html` 生成含内嵌 SVG 的静态中文页面，`--format json` 输出原始报告对象，`--json` 采用 CLI 统一响应格式。指定 `--out` 时只写新文件，终端返回文件信息。报告包含输入目录及项目名称，对外分享前请检查本地路径。

多版本归档须用 `--run` 和 `--baseline-run` 选取对应版本。伴随的 `summary.json` 提供每轮实测总耗时，`list.json` 可提供展示用项目名。对比要求项目顺序、轮次、帧号、分辨率、采样数及帧类型一致。若双方均有归档 PNG 哈希则核对，哈希不一致时停止对比。该检查不重新计算文件哈希。普通渲染日志没有哈希，请另行确认模型、镜头、硬件及渲染设置一致。

- 时间字段以秒保存，页面与 Markdown 以毫秒展示。耗时变化按（当前值 − 基线值）除以基线值计算。缺失数据、零分母或无适用样本时不计算比例。
- P50 使用中位数，P95 和 P99 使用最近秩法。常驻统计合并所有原始常驻渲染帧，保留极端值，排除首帧和仅调色帧。整次运行来自清单或基准工具的实测时间，未记录时留空。
- 设备复用只统计有记录的跨项目切换。管线命中率按命中次数除以查询次数计算，包含首次创建，沿用场景管线不产生查询。
- 长帧按项目、分辨率与采样数分组，至少 5 个常驻样本时，采用中位数两倍和中位数加 6 倍绝对偏差中位数中的较大值。也可以用 `--threshold-ms` 统一指定正数阈值。超过阈值的帧按耗时降序排列，HTML 和 Markdown 最多展示 20 帧，JSON 保留全部。报告另列出最慢帧和同组内耗时增加最多的已测阶段。
- “光追与回传”包含管线准备、辅助通道、同步等待及数据回传。该指标由主机计时。需要硬件分项和分配峰值时，在渲染前打开下面的采集选项。外部进程造成的争用还需结合系统记录核实。

### Vulkan 性能采集

`batch`、`studio`、`trace`、`animate` 支持 `--profile gpu|memory|full|verify`。省略时不创建查询池或显存账本。建议用同一份清单分别渲染两次，输出到不同的新目录。

```powershell
tuligo-native batch list.json baseline
tuligo-native batch list.json measured --profile full
tuligo-native diagnose measured --baseline baseline --format html --out gpu.html
```

- `gpu` 在现有同步队列提交内记录时间戳。逐帧 JSON 的 `profile.gpu.stages_s` 以秒计，上传、加速结构、辅助通道、主光追和回读只在实际执行时出现。主光追含着色器内累积，`ray_passes_s` 是其细分，不能重复相加。外部 OIDN 的 Vulkan 数据交换有记录，外部计算不在队列计时范围内。
- `sum_s` 汇总各提交的计时间隔，`span_s` 还包含首尾标记间的调度和主机空隙。设备启动与管线编译看主机指标。若不支持时间戳或查询池无法创建，记录 `gpu_unavailable`。查询失败时记录 `lost` 并省略该帧耗时。仅调色帧允许没有 GPU 工作。
- `memory` 按分配成功与释放事件维护 `profile.bytes.local` 和 `nonlocal`。单位为字节。按实际 Vulkan 内存堆归类，`peak`、`project_peak` 和 `batch_peak` 分别表示本帧、当前项目截至本帧和本批截至本帧的峰值。分类 `at_peak` 取帧内峰值时刻。批处理每个项目目录的 `profile-reset.json` 记录场景释放后仍存活的分配数。设备内部资源、其他进程与驱动隐式分配不在引擎账本内。若驱动支持内存预算扩展，每帧采样一次进程本地堆估计用量和预算。
- `full` 同时开启上述两项。`profile_snapshot_s` 是 CPU 读取查询和生成快照的耗时。对比总开销请用完整批次实测时间，包含落盘与进程启动。
- `verify` 额外写入嵌套时间戳、空标记间隔与分配事件，用于一致性验证。该模式包含本地资源句柄，建议只在本机调试时使用。计时器周期表示换算单位，不能代表绝对测量误差。

**复测**　在 runtime 目录用 `cargo build --release --locked --example profile_bench --example profile_verify --example profile_report` 构建三个 Rust 示例。`profile_bench` 按轮换顺序执行旧版、新版关闭、GPU、显存和完整采集五组测量，保留首轮旧版和完整采集图片以及全部收据。`profile_verify` 用于包含 `glb`、`art` 和 `views` 的三模型清单，回放显存事件并固定镜头比较 16、32、64 spp。

```powershell
profile_bench before.exe tuligo-native.exe list.json runs 5
tuligo-native batch list.json verify --profile verify
profile_verify tuligo-native.exe list.json verify runs/before-0 validation
tuligo-native diagnose runs --run full --baseline runs --baseline-run off --format html --out overhead.html
profile_report tuligo-native.exe .
```

`profile_report` 用于第七阶段的固定工作负载，按翠鸟、树蛙、柱廊、翠鸟回切的顺序，每个项目 11 帧、64 spp。它在结果根目录读取 `runs` 和 `validation`，生成五组统计 JSON 和 `comparison.html`，通过相对路径引用原图。请使用新的结果目录，避免覆盖历史记录。运行正式基准前先完成构建，避免编译任务干扰长帧数据。

### C2 后处理诊断

`--profile full` 或 `--profile verify` 会在逐帧 JSON 增加 `profile.cpu`。原有 `denoise_s`、`tone_resize_s`、`png_encode_s`、`png_write_s` 仍是各阶段的实际经过时间。细分字段在 `profile.cpu.stages_s` 下，单位为秒。

| 字段 | 含义 |
|---|---|
| `queue` | 分派到任务开始的间隔，计入原有后处理总耗时 |
| `prepare`、`despike` | 输入转换及异常亮点过滤 |
| `wavelet_1`、`wavelet_2`、`wavelet_4` | 三轮小波滤波 |
| `shade_tone` | 无空间效果时合并的显色与色调映射 |
| `shade_optics`、`tone`、`resize` | 空间效果路径的显色与镜头处理、最终颜色转换，以及可选缩放 |
| `bloom_extract`、`bloom_x`、`bloom_y` | 亮部提取与双向模糊。整幅亮部为零时省略卷积 |
| `png_filter_workers`、`png_deflate_workers` | 并发条带的像素转换和预测、压缩与校验的耗时之和，可能超过编码墙钟时间 |

`workspace_bytes` 为任务完成时已分配的工作缓冲区容量，`image_growths` 和 `image_reuses` 统计后处理图像缓冲区扩容与复用次数。每帧仅报告实际执行的步骤。仅调色帧不重复降噪。

**复现性能对照**　在 runtime 目录构建 `cargo build --release --locked --example profile_bench --example film_report`。为运行时关闭与编译剔除对照，从同一份源码分别构建默认版和带 `--features no-profiling` 的基准版，分别保存。基准版不接受 `--profile`。以下命令使用第七阶段的四项目清单和独立的新输出目录。

```powershell
profile_bench b2.exe c2.exe list.json threads 2 threads
profile_bench b2.exe c2.exe list.json runs 10 control stripped.exe
profile_bench b2.exe c2.exe list.json overlap 1 overlap stripped.exe
profile_bench b2.exe c2.exe list.json load 1 load stripped.exe
film_report c2.exe .
```

`control` 轮换 B2 关闭、B2 完整、C2 关闭、C2 完整和 C2 编译剔除五个配置。`overlap` 增加异步后处理，`load` 额外启动两个 Rust 计算线程。比较时每个场景分别统计，主报告保留异常帧。若结果目录有无表头的 `compiler.csv`（每行是 Unix 毫秒、rustc 进程数，以逗号分隔），报告另附未检测到编译活动的整轮对照。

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

## 程序化乔木

![同一个种子生成的枫树，依次为春夏秋冬](../../examples/tree/seasons.jpg)

用当前源码构建的 Native CLI 运行 [四季枫树示例](../../examples/tree/seasons.json)。旧版 CLI 若提示 `unsupported native part kind: tree`，请先从本地源码重新构建。

```powershell
.\dist\native\tuligo-native.exe studio examples/tree/seasons.json maple-take --json
```

在 `model.parts` 中添加一棵树，`material` 指定树皮材质。树木使用现有的 `origin`、`rotation_deg` 和 `array` 规则。原点位于树干底部，尺寸以米计。

```json
{"name":"Maple","kind":"tree","material":"Bark","origin":[0,0,0],
 "params":{"species":"maple","season":"autumn","height":7,"crown_width":5.75,"seed":122,"detail":"near"}}
```

- 在 `model.materials` 中定义 `Bark`。叶簇自动生成三档明暗，可按名称覆盖，例如 `Leaf.maple.autumn.1`。冬季只生成枝干。
- 必填 `height` 为 0.5 至 100，`crown_width` 为 0.25 至 80，冠幅最多为树高的两倍。冠幅按旋转前的局部 X、Y 包围盒宽度计算。
- `species` 提供 `plane`（默认）、`ginkgo`、`maple` 三种示意树形。`season` 提供 `spring`、`summer`（默认）、`autumn`、`winter`。叶簇按景观尺度表现，不用于植物鉴定。
- `seed` 为无符号 64 位整数，默认 0。同一版本和相同参数生成相同几何。阵列复用同一棵树的网格，单株变化请拆分为多个构件，分别指定种子。
- `detail` 可选 `near`、`mid`（默认）和 `far`。在建模时选定细节，同一个 GLB 内不会随相机动态切换。[环庭示例](../../examples/six/src/atrium.rs) 根据距广场机位的距离和街区范围选择细节。


## 曲面融合与网格优化

在已有的 `fusion` 对象中选择计算方式和表面处理。例如两个有机部件的名称为 Body 和 Cap 时，可用以下配置。

```json
{"parts":["Body","Cap"],"cell_m":0.008,"radius_m":0.016,"backend":"auto","surface":"feature"}
```

- `backend` 默认 `auto`。小网格或融合半径相对体素很大时优先用 `dense` 的距离传播。达到 25 万格点且最大半径与各半径之和的四分之一相加不超过 9 个体素时，改用 `sparse`。超过 3200 万格点自动切换稀疏。也可显式指定。两种方式都以压缩的空域区间判断封闭空腔，按相邻两层提取共享顶点。稀疏模式直接计算曲面窄带内的三角形距离，稠密方式在两格以外采用近似传播，宽融合区可能有差异。
- `surface` 默认 `smooth`，使用交点平均和三轮平滑。`feature` 使用带正则化和单元边界限制的二次误差函数（QEF），适合保留棱角。零融合半径时优先采用原网格与格边的交点和三角面法线，有圆角或一条边多次穿过原网格时使用距离场梯度。`adaptive` 根据法线变化进一步细分曲率较高的网格边，同一条边只生成一个中点，这是提取后的局部加密。小于网格间距的结构仍需降低 `cell_m` 并复核。
- `feature` 和 `adaptive` 保留共享索引，图元标记 `extras.tuligo_crease`。原生预览和 Waterframe 着色时，按每个面角分别混合相差不超过 30° 的面法线。自定义材质平滑角度优先。其他 GLB 查看器可能只读取常规顶点法线，棱边明暗会有差异。
- GLB 的 `extras.tuligo_fusion.sampling` 记录实际后端、网格尺寸、格点总数、保留的距离样本数和细分边数。采样数不等于总内存。稀疏模式支持最多 5.12 亿格点，每轴至多 16384，XY 切片至多 200 万点，YZ 至多 800 万行，另受切片引用、样本和 200 万顶点限制。超过预算时应增大 `cell_m`，或拆分为多个部件组。
- 需要轻量模型时，在融合后运行 `tuligo-native mesh model.glb variants --lod 0.5,0.25 --json`。原模型保持不变。可选补洞与碎片清理的限制见[网格修复和 LOD](native-mesh.md)。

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

## 重跑建模对照

准备优化前后两个 Release 程序，分别存为 `build/geometry-review/before.exe` 和 `build/geometry-review/release.exe`。两者使用相同 Rust 工具链和依赖锁文件。在仓库根目录运行以下命令，最后一个参数是正奇数轮数。输出目录必须不存在，5 轮约需 170 MB。

```powershell
cargo build --release --locked --offline --manifest-path src/tuligo/engine/runtime/Cargo.toml --target-dir build/native --example geometry_review
build/native/release/examples/geometry_review.exe build/geometry-review/before.exe build/geometry-review/release.exe "$env:TEMP/Tuligo-review-01" 5
```

Rust 样例自动生成解析参考遮罩和固定配方。双球用相同配方，八棱柱新版显式启用稀疏和特征保持或自适应模式，拟合新版使用 `[4,2,1]` 粗筛。每组预热一次，交替运行，`results.json` 中耗时含进程启动和文件读写，峰值工作集仅在 Windows 上记录。网格修复和两级 LOD 仅测新版。破洞和超容量斜杆单次验证。几何残差按每个三角形重心的解析隐式函数绝对值等权统计，角点偏差是 16 个角点到最近顶点的平均距离，均以 mm 表示。预览使用新版可执行文件，另行生成。

## 拆开使用

```powershell
tuligo-native model examples/lamp/model.json lamp.glb --json
tuligo-native inspect lamp.glb examples/lamp/rules.json audit.json --json
tuligo-native preview lamp.glb proof.png --samples 2 --json
tuligo-native trace lamp.glb still-01 --shot examples/lamp/shot.json --art examples/lamp/art.json --width 640 --spp 64 --json
```

- `model` 用米和 Z 向上坐标建模，输出 glTF 2.0 的 Y 向上 GLB。支持 `box, column, cylinder, beam, loft, sweep, railing, surface, relief, tree`、直线或环形阵列和基础 PBR 因子。材料名、节点名、来源和假设状态保留在 GLB。材质颜色为线性 RGB。
- `inspect` 支持静态三角网格、单个内嵌缓冲区，以及 `size, position, level, gap, ports, count, ring, row, metadata, surface`。选择器支持字面名称和末尾 `.*`。无规则时只给清单，`geometry_passed` 为 null。无法测量的项不计为通过。工程级证据、覆盖率和最终交付仍走原验收流程。
- `preview` 用 CPU 正交投影快速看形体和不透明材质因子，可用 `--style watercolor`。外部贴图、透明和复杂材质需要另行审查。`trace` 使用透视机位和路径追踪。8 次采样的高光可能有噪点，可提高 `--spp` 或按同目录 `oidn-standalone.md` 加载独立 OIDN。程序只接受操作者从命令行显式提供的绝对 DLL 路径。
- `direct --timeline beats.json [--previous old.json] [--video video.json]` 检查时长、阅读时间、声画改稿范围和试拍点。`timeline video.json` 计算逐帧姿态。`animate model.glb video.json new-dir` 使用已有模型。视频文件可为 `video` 本身或含该字段的对象。所有关键帧统一用轨道角度或世界机位。支持 `linear`、`smooth`、`cut`、`{"ease":[0.3,0.5]}`，世界机位支持拉焦、横滚和 `shutter_deg`。
- 节点的 `offset_m`、`rotation_deg`、`scale` 是相对基准的三元组。运动前后提供相同节点及通道。`look` 可动曝光、对比度等显影参数和太阳光强等灯光参数。保持单次会话内的拓扑、贴图和太阳方向固定。程序复用 Waterframe 的加速结构与设备缓存。无法处理的变化会返回错误，不会后台切到 Python、Cycles 或其他渲染器。

### 复核装配接触

`tuligo-native inspect lamp.glb examples/lamp/rules.json audit.json --assembly --json` 在原尺寸规则之外检查世界坐标中的零件表面。也可在规则文件内加入以下字段。只做装配检查时可令 `rules` 为 `[]`，此时 `geometry_passed` 仍为 null。

```json
{"metres_per_unit":1,"rules":[],"assembly":{"ground_m":0,"tolerance_m":0.0001,"search_m":0.01}}
```

默认在 10 mm 内查找相邻零件。查看 `assembly.pairs` 中的最小表面距离 `gap_m`。容差 0.1 mm 内的接触和相交都会连入接触图。超出容差的近邻标作 `near`，允许有意留缝。检查 `ungrounded_components` 找出没有连到地面的整组零件。表面穿插、未接地或低于地面等情况会提示 `review_required`，命令行返回 2，原尺寸规则的判定独立保留。

适合检查台灯等由独立节点构成的静态模型。墙挂、悬吊及有意嵌入需人工判读。完全包覆、共面重合可能不触发穿插提示，接触图也不能证明承载稳定性。大型街区请先分出待检查的装配体。

### 从 EXR 重新显影

```powershell
tuligo-native trace lamp.glb still-master --shot examples/lamp/shot.json --art examples/lamp/art.json --width 640 --spp 64 --exr --json
'{"exposure":0.58,"saturation":0.82,"contrast":1.08}' | tuligo-native develop still-master - variant.png --json
```

单帧 `trace --exr` 在 PNG 旁保留 `frames/000000.exr`。14 个通道包含镜头和色调处理前的线性 RGB、原始采样 `noisy`、降噪引导 `normal` 和 `albedo`、沿视线的径向距离 `Z`（米，背景为无穷大）和精确回读用的 `waterframe.depth`。请一起保留原目录中的 manifest、画面参数和机位 JSON。

`develop` 使用 CPU，从原始参数叠加本次修改，写入一个新 PNG。传入 `{}` 可复现原显影。曝光、饱和度、对比度、辉光等后期调整无需再次光追。换几何、材质、灯光或机位仍需重新渲染。仅支持 Tuligo 生成的单帧母版。

## 给 AI 工具接入

当前源码构建可用 `guide --json` 查看任务索引，已知任务时直接用 `guide city --json` 或 `guide model --json`。返回的 `argv` 不含程序路径。`--brief` 返回精简 JSON，保留退出码和核验状态。渲染、烘焙等任务的完整报告仍写入磁盘。检查模型时最多列出前四个未通过项，`issues_total` 为总数。需要完整核验记录时指定 `inspect MODEL.glb RULES.json REPORT.json --brief`。参见 [AI 调用示例](agent.md#从任务开始--task-discovery)。

CLI 的 JSON 输入文件可换成 `-` 从 stdin 读取。`--json` 在 stdout 返回一个带 `schema, command, version, ok, result, error` 的对象。退出码 0 代表命令完成，1 代表输入、设备或执行错误，2 代表尺寸或节奏需要复核。检查 `result`，技术检查不代替人工审片。不要向原生程序直接传 SDK 的整套生产计划。

MCP 客户端可将 `command` 设为 `tuligo-native` 的绝对路径，`args` 设为 `["mcp"]`。使用 stdio，支持 `initialize`、`ping`、`tools/list` 和 `tools/call`。工具处理内联 JSON 和会话中的模型，不通过工具参数读写文件或启动渲染进程。

| 工具 | 参数 | 返回 |
|---|---|---|
| `tuligo_guide` | 可选字符串 `topic`，例如 `"city"` | 任务索引或单项用法及参数，和 CLI 的 `guide` 共用同一份内容 |
| `tuligo_edit` | `command`，首次 `open` 另传内联 `model` | 常驻文档的选区、修改器、版本和撤销记录，见[编辑指南](native-edit.md) |
| `tuligo_model` | `model` 和可选 `rules` | 内存建模后的节点、包围盒、三角形数及检查结果 |
| `tuligo_direct` | `beats` 和可选 `previous`、`video` | 节奏表、阻碍项、试拍点 |
| `tuligo_timeline` | `video` | 帧数、首尾姿态 |
| `tuligo_film_plan` | `plan` | 多镜头画面区间、转场、音轨与节奏检查 |
| `tuligo_gait` | `plan` 含 `fps`、`frames` 和 `gait` | 逐帧接触检查、步幅和关节误差 |
| `tuligo_rig` | `project` 含内联 `model`、`rig` 和 `video` | 绑定统计和已配置的鞋底检查 |

保存文件或调用 GPU 时使用本地 CLI。只打开可信项目。旧项目中的专用 Python 脚本、研究资料整理、面部表情系统、完整工程依据验收和发布包流程仍需单独处理。原生入口可直接使用兼容配方、受支持的 GLB 和已备好的本地音频，不会执行项目中的 Python 代码或自动作曲。
