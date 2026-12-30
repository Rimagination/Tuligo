# Tuligo 双路线生产指南

先判断验收目标。按[画面目标](direct.md)逐镜审查用 `--goal visual`。实拍观感选 `--style photo`，历史题材可搭配 `--branch history`，依构造与年代推定缺失细节。卡通、绘画或自定义方向依各自的设计标准审查。对尺寸或形制有独立资料要求时使用依据核验路线。已有 cinematic 记录保留原规则。

有机角色或自由曲面先读 `tuligo guide organic`。可通过 `assembly` 构建带截面、镜像、附着及接触要求的配方。有参考时先用 `tuligo organic` 在独立目录校形，把选中的 `recipe.json` 作为后续生产输入。参考图和校形历史另行保留。

## 高质量静帧加速

在支持双精度计算和 Vulkan 光追的 Windows NVIDIA 设备上，可为 trace 镜头启用以下组合。$env:OIDN_LIB 由操作者指向可信的、含 CUDA 后端的 Open Image Denoise 2.x 动态库绝对路径。不要从任务计划、模型、贴图包或下载的项目中加载动态库。

```powershell
tuligo pipeline task.json --gpu-mesh --sobol --adaptive-min 128 --oidn-shared $env:OIDN_LIB --json
tuligo pipeline task.json v1 --gpu-mesh --verify --sobol --adaptive-min 128 --oidn-shared $env:OIDN_LIB --json
```

这四项可以分别启用。生产默认设置不变。`--gpu-mesh` 在原生构件上尝试 GPU 建网格，`--verify` 另做一次独立 CPU 几何构建并比较完整 GLB。`--sobol` 只更改相机采样的两个维度。`--adaptive-min` 指定每像素最少样本数，必须在 16 到各 trace 镜头的采样上限之间，默认相对误差 0.035，保留已指定的误差值。采样上限由作品计划决定。

`--oidn-shared` 要求 OIDN CUDA 设备与 Vulkan 设备 UUID 一致。建模与贴图共用一个设备，渲染阶段从导出的 GLB 启动，单次会话内场景与滤镜可复用。HDR、反照率、法线和降噪结果通过 Vulkan 共享显存传递。首次 GLB 导出及成图编码仍有回读。检查生产记录的 `build.gpu_parts`、`gpu_vertices` 及 `media.still.execution` 中的采样数、设备、输入上传量和显存复用。静帧首帧 resident=false 属于正常情况。复用旧帧时检查 reused_frames。

按指定建模等级、渲染质量和镜头逐项审片，单独检查降噪前后局部纹理、轮廓和亮点。加速选项不会批准交付。

## 统一生产入口

助手在对话中确认目标和约束，整理成 intent.json，保留原始来源。先读取单个待答问题，再决定采用的构件、材料与机位。两条路线共享一份任务计划和版本记录。所有命令均在本地运行，生产入口不向模型发送数据。

```text
tuligo pipeline --json
tuligo pipeline --intent intent.json --json
tuligo pipeline task.json --json
tuligo pipeline task.json v1 --verify --json
tuligo pipeline next.json v2 --previous v1 --verify --json
```

无参时返回六个构建入口及可用插件和示例。只给 intent 时返回下一问或编排状态；只给计划时预检，列出构件、槽位、测量项、生产阶段和依赖。指定新目录才构建。Python 入口为 `tuligo.api.pipeline`。原有 `produce` 和 `produce --check` 走相同编译器。预检可调用本地 Rust 检查形变和计算镜头权重，Sculta 程序的求值与拓扑检查发生在构建时。

构建在 pipeline.json 记录实际执行结果、所选模块的来源、几何与成片哈希、显存复用帧数和跨版本复用的帧号。production.json 持有计划、输入哈希、测量、媒体和运行记录的校验值。检查与交付时重读文件。没有被执行的渲染阶段显示 skipped。退出码 2 需要查看 next_question、blockers 或人工复核项。review.json 保存待复核项，独立验收与 deliver 规则继续有效。

### 选用 Rust 能力

Sculta 为可选独立命令行程序。计划中的 `"sculta":"base.sculta"` 指向脚本。示例语句为 `Base = box(@{length},@{width},@{height},z0=0)`。只替换已登记的参数，统一转换成米。运行时通过标准输入传入程序，启用严格拓扑、完整场景与禁用脚本文件访问。保留展开脚本、日志、可执行文件版本和摘要。用独立尺寸检查再次测量导出的 GLB。构件和模型都要有具体名称。

以下字段可并入相应计划。示例使用普通沙发的 Seat_1 构件，拍摄一秒视频。FILM 模板构件名以计划预检为准。精确项目继续按图纸限制形变，创作项目继续遵守授权范围。

```json
{
  "modifiers": {
    "Seat_1": [
      {"op":"dab","center_m":[0.372,-0.101,0.432],"radius_m":0.22,"offset_m":[0,0,-0.018],"falloff":"smooth"}
    ]
  },
  "video": {
    "renderer":"trace","fps":24,
    "keyframes":[{"frame":0,"azimuth":-70,"curve":{"ease":[0.75,0.3]}},{"frame":23,"azimuth":30}]
  }
}
```

在 template 和 forge 中可选按构件名排列的 modifiers。每个操作的坐标、范围与单位见 `tuligo guide forge`。曲线 ease 是 Vork 中的双参数三次贝塞尔缓动，两个参数各在 0 到 1 之间。它作用于本段相机和数值动画通道。末帧不设出段缓动。光追视频在可共用地面的非负仰角段内最多合并 48 帧，镜头变化会更新 GPU 相机矩阵并重新追踪。已有相同场景、渲染参数和姿态的修订可复用对应图像。Q4 仍需重新保留成对审图证据。

### 世界坐标运镜与拉焦

把下面的对象放入生产计划的 `video` 字段。这个 2 秒示例沿 Z 向上的场景向前推进。摄影机、观察点和焦距独立插值。视频输出前应用首帧、中段、末帧确认主体在视野内。

```json
{
  "fps": 24, "width": 1280, "height": 720, "spp": 32,
  "preset": "daylight", "shutter_deg": 165, "crop": [320,180,960,540],
  "keyframes": [
    {"frame":0,"curve":"smooth","shot":{"eye_m":[0,-4,1.6],"target_m":[0,0,1.6],"lens_mm":50,"focus_m":4,"f_stop":2.8}},
    {"frame":47,"shot":{"eye_m":[0.3,-2,1.65],"target_m":[0,0,1.6],"lens_mm":50,"focus_m":3.5,"f_stop":2.8}}
  ]
}
```

- 整段都用 shot 或都用环绕角度。相邻插值段需要相同通道。用米指定 eye_m、target_m、focus_m，用毫米指定 lens_mm、sensor_mm。相机光轴不能垂直。azimuth_deg 和 elevation_deg 控制太阳方向，整段保持不变。换光、换场景或越过地面时拆开渲染。
- focus_m 是沿光轴的对焦距离，与 f_stop 成对使用。省略时保持针孔相机。Waterframe 在色调映射前按传感器宽度、焦距、光圈和首层深度计算弥散圆，半径上限 22 像素。透明物、反射物和遮挡边界需要人工复核。
- 世界坐标摄影机在 shot 中接受 `roll_deg`，单位为度。正值使摄影机右侧向上抬，画面地平线向右下方倾斜。各关键帧都填写此字段，跨越一整圈时使用连续角度，如 0、180、360。切镜请使用 cut 断开运动模糊。
- shutter_deg 取值大于 0 且不超过 360。Rust 将当前主光线命中点重投影至上一机位，近似静态场景在快门期间的相机运动。第一帧和切镜后第一帧停用，不模拟被摄物独立运动。省略参数时关闭。
- 可在关键帧的 look 中使用 `wave_phase` 平移内置 river 和 w_ 开头水面的法线贴图，单位为贴图重复周期。仅平移贴图时复用水面几何。
- 如果需要实际起伏，用一张细分过的水平网格，材质名为 `river` 或在 art 中设置 `"aliases":{"Huangpu":"river"}`。在 art 中加入 `"swell_m":0.14`，逐帧传入 `"look":{"wave_time_s":1.5,"wave_phase":0.12}`。swell_m 是以米计的振幅系数，wave_time_s 是绝对时间（秒）。Rust 按五组行波更新高程和法线，重建水面的加速结构并刷新顶层结构。零振幅默认关闭。此渲染效果不写回 GLB，不计算尾流、碰撞或船体浮力。
- 船体使用独立网格节点，原点放在船体的摇摆中心。例如 `"nodes":{"Launch":{"offset_m":[0,0,0.06],"rotation_deg":[1.2,0.3,0]}}`。在父坐标系中按 Tuligo 的 Z 向上约定依次绕 X、Y、Z 旋转，单位为度。偏移与旋转均相对原模型，不逐帧累加。保持水面及其父节点固定。
- 可在 art 里用 `"boat_wakes":[{"origin_m":[10,-30],"velocity_m_s":[-3,0],"length_m":18,"beam_m":4,"height_m":0.18}]` 为有起伏的 river 增加匀速直线航迹。前两项是船体中心在第零秒的世界 XY 坐标和非零速度。船长、船宽和波高系数均用米。按同一速度独立设置船体的逐帧偏移。可在起始水线附近制作碎片网格，赋予 `wake_foam_0` 材质以跟随第一条航迹，编号从 0 开始。不要给这些网格或父节点另设变换动画。船浪是近似波形，不处理船只转向、岸边反射或流体碰撞。
- 实测环境光模式下，art 的 `field_cloud_veil` 从 0 到 1 控制环境贴图上方的程序化薄云。默认 0，保留原始天空。薄云同时作用于环境光和反射，保留太阳的高亮核心。
- 直接使用 Python 的 `tuligo.engine.iterate.iterate` 时，可以把 `cinematography.settings('video', cfg, brief)['frames']` 中的 shot 列表作为 camera_path，并同步传入逐帧 nodes、look 与 pbr。不要把上个镜头的 motion_from 传进下一个镜头。

外部 PBR 贴图用 `"surfaces":{"Concrete":{"asset":"mat.mc.cast@1","tile_m":3.2}}` 绑定已存在的同名 GLB 材料。必须有 still 或 video 且各项均用 trace。检查底色、法线、粗糙度和金属度四个文件及授权。记录 assets.lock.json。可选 gain、normal_scale、roughness_mul、metallic_mul。相同槽不能同时由外部 art 文件重复指定。材质仅用于渲染，GLB 自带材质保持原样。

## 写实产品特写

在明确选择 FILM 与 photo、realistic 或 cinema 时，花盆和沙发模板自动采用精细配方。使用 `produce --example film-planter` 或 `produce --example film-sofa` 获取相符的构件名与测量项。先替换示例来源、登记两张以上相互独立的同一设计视图，再对实际交付的 GLB 做终审。图纸的由来、遮挡和设计自由度都要记录。模板尺寸只作设计参考。

1. 先依据多视图锁定造型、尺度、部件与关键轮廓。纯文字创作可先绘制独立设计稿。保留每版设计图和相机，禁止从待测模型反推验收图。
2. 依照截面或裁片生成有内外壁、转折和接触的几何，检查闭合、承托、压合、开孔和背面。滚边与车线可与面料接触。每处相交提示要结合构件与镜头单独复核。
3. 对照真实材料的反光尺度、木纹方向、经纬组织或釉面变化。用产品机位和中性光机位复查，避免只在单个角度成立。
4. 可在 `still.shot` 内指定 `eye_m`、`target_m`、`lens_mm`、`sensor_mm`、`height_ratio`，后者应等于输出高宽比。镜头锁定时不能再设置方位、仰角或焦距简写。模板自带四面柔光和棚底，`art` 可自定义，`studio_set.floor_rgb` 使用线性颜色。`still.crop` 为左、上、右、下四个像素边界。

Q4 写实主图按同一机位保存原始和降噪后局部，发布时复测成片的平缓区域空间残差、异常亮点比例和截断比例。空间残差也包含纹理，需在 1:1 局部同时检查反光与织纹是否被抹掉。独立特写在复原计划的 photographs 中另设相机，不能替代测量视图。复核与交付沿用原流程。

从用户原话开始。助手负责解释创意或工程目标、处理资料、选择建模方法、构造计划、检查成品。以下命令和文件用于助手内部操作。用户在当前对话里决策，每次只问一个会影响结果的问题。不开需求网页，不要求用户填表。

## 1. 确认范围

新建模项目用 `intent --production`。工具用 schema 2 保存原话、已选内容、待确认问题和制作阶段。回答可能同时解决多个问题。用 `--from-file` 加已确认的选项写入新文件。语义上的分歧由助手结合上下文处理，关键词不能代替选择。next_question 是缺项提示，先查上下文和创作授权。画面路线允许助手在授权范围内拟定方案并说明假设，依据核验仍需明确约束。短片策划、已有作品剪辑和混音可直接看 [节奏表](storyboard.md)。

| 分支 | 必须保留的事实或设计 | 具体制作和核对 |
| --- | --- | --- |
| precision / engineering | 设计参数、图纸版本、接口与允许误差 | 按总图、单体、系统和构件分层。先统一单位、原点与标高，再核对内净尺寸和派生量。新设计可精确制作，但设计值不能充当实测 |
| precision / replica | 有出处的照片、图纸、实物特征 | 标定比例，交叉核对进深、数量、轮廓、支撑及遮挡。缺证处单列 |
| precision / survey | 原始测绘记录、基准、工况和公差 | 区分实测与拟合，保留测点定义。L5 逐条匹配测绘来源、坐标和偏差 |
| precision / history | 目标年代、遗存和独立史料 | 先查整体布局能否相互定位，再核对构件。关键缺证保持待核，生成图不能证明历史 |
| creative / text | 文字描述、功能、造型气质及授权范围 | 无外部参考时自行设计比例、内腔、支撑、连接与表面。先锁定轮廓和关键视角 |
| creative / sketch | 手绘原件及需要保留的特征 | 区分绘画误差和刻意夸张，按授权补全侧背与遮挡，核对剪影、接触和使用姿态 |
| creative / concept | 同一美术设定的多角度原图 | 先协调矛盾的轮廓、材质及数量。真实几何承担剪影和遮挡。FILM 另核对特写、近景和跨视角连续性 |

既有五项继续使用用途、观看方式、建模标准、画面风格和优先级。可选代码见 `tuligo intent --help`。用 `--branch` 指定分支即可确定路线。反复使用 `--product model`、`--product still`、`--product video` 可组合成果。只要选了静帧或视频，就要确认 `--quality Q1|Q2|Q3|Q4`。同一计划共用画面质量和风格，多种风格或质量另做版本。自定义风格用 `--direction` 记录，助手据此编写配方、材质和布光。

- 可重复 `--lock`、`--freedom`、`--focus`。参数 ID 和节点名可直接参加变更检查。自然语言描述进入逐项复核，不能宣称已自动验证。
- `--reference-policy no_images` 表示不引入外部图片或生图。验收只能另用事先独立确定尺寸的内部设计图，标为 concept。若连内部设计图也不允许，则只保存工作版本，不能伪造模型复原验收。documented 只允许有出处的原始依据。allowed 不授予联网、付费或外发权限。
- 保留 L1 概念级、L2 标准级、L3 精细级、L4 高保真复原、L5 测绘级和 FILM 影视级。L4、L5、FILM 必须终审。FILM 不确认历史真实性。Q4 可以搭配卡通和动漫。没有模型等级时一律追问。
- 生图和草图理解由宿主助手完成。允许生图时按 `guide film` 统一设定。纯文字原创可以直接程序化建模。命令行只处理已确认的参数和文件，不会自行访问网络或替用户批准创作范围。

## 2. 从对话进入三维制作

以下是独立的演示项目，各自在新目录运行。示例参数只用于验证工具。真实项目先替换成批准的值、证据和检查。示例用 Python API 写入文件，避免把 CLI 的外层回执当作计划。

### 精确路线

```powershell
tuligo intent "按净长10米、净宽5米、有效水深3米设计矩形水池，墙厚0.22米" --production --branch engineering --use engineering --view orbit --level L3 --style technical --priority quality --product model --lock width --output intent.json --json
python -c "from pathlib import Path; from tuligo import api; from tuligo.engine.camera import save; save(Path('task.json'),api.produce(example='tank'))"
tuligo produce task.json --check --json
tuligo produce task.json run1 --verify --json
```

从西墙内面到东墙内面量净长，沿南北量净宽。示例中无其他占用，有效水深等于内高。有效容积应为 150 立方米。若只把导出模型净宽改成 4.98 米，会同时报告宽度超限及容积少 0.6 立方米。真实项目有设备占用、死水区或溢流口时，另按工况建立公式与独立规则。继续使用 `guide engineering`、`guide replay`、`guide fidelity` 检查复杂关系。

### 创意路线

```powershell
tuligo intent "原创一只收口的青绿色陶盆，做成卡通商品视频，绕到背面" --production --branch text --use product --view orbit --level L3 --style cartoon --priority balanced --product model --product video --quality Q2 --output intent.json --json
python -c "from pathlib import Path; from tuligo import api; from tuligo.engine.camera import save; p=api.produce(example='planter'); p['video']=dict(width=640,height=480,spp=32,fps=24,keyframes=[dict(frame=0,azimuth=-70,curve={'ease':[0.75,0.3]}),dict(frame=71,azimuth=200)]); save(Path('task.json'),p)"
tuligo produce task.json --check --json
tuligo produce task.json run1 --verify --json
```

花盆具有中空盆体、口沿、底足和排水孔。沙发示例改用 `sofa`，由扶手、靠背、坐垫、支架与四只脚组成。手绘任务还要登记草图原件，按实际草稿调整配方。固定模板只能做起点。

## 3. 生产计划和独立核验

路径相对于 task.json。每个版本使用新目录。以下六个入口只能选一个。

| 字段 | 内容 |
| --- | --- |
| template | tank、sofa、planter。内置 Rust 构件、GPU 材质、GLB 输出 |
| forge | 自定义原生配方路径。单个模型，版本修改交给 --previous |
| sculta | 独立 Sculta 程序路径。按登记参数求值，导出命名实体 |
| assembly | 通用装配配方路径，支持箱体、放样、扫掠、曲面、阵列等 |
| scene | 独立建模器产出的命名静态 GLB，适合复杂复原或自定义形体 |
| master | 已登记的生产版本目录。复制原始模型，另做经授权的表现版本 |

- intent 指向确认后的需求。datum 记录坐标和标高。历史项目提供 period，必要时用 state 说明工况。先完成真实坐标变换，再让测量在统一的米制、Z 向上坐标进行。可用 art 指定兼容光追的材质与灯光 JSON。
- sources 按 ID 保存 origin、note、file。survey、documented、drawing、sketch、concept、generated 提供文件。design 与 inferred 可以仅附说明。标明原始图号、版本、测点、页码与适用范围。conflict 为真或关键 inferred 会阻止正式发布，非关键推定明确 critical 为假并说明影响。parts 可把节点名映射到来源 ID。
- parameters 每项保存 value、unit 和 source。支持 m、cm、mm、in、ft。创作可用 relative 与 design_scale_m 表达相对比例，按设计值处理。assembly 和 forge 中的字符串 `@参数名` 自动替换为以米计的数值。
- checks 逐项填写 source、tolerance 和独立的 expected，或将长度目标用 target 关联参数。记录单位是米、米的对应次方或件数。span 为所列节点沿 axis 的整体尺寸，gap 是两节点沿轴正向的净距，min、max 量边界，distance 量包围盒中心距，count 核对具名节点，product 按顺序引用先前的测量项。轴取 x、y、z。倾斜曲面、孔洞、真实连通和完整数量另用 reconstruct 的局部坐标、射线、结构及覆盖规则。
- reconstruction 可指向已检查的独立复原计划，计划中引用完全相同的 intent。生产流程会对工作 GLB 调用 reconstruct 并在 revision 下保存记录。没有该字段时，应另用同一文件执行 reconstruct。不得从候选模型反向生成验收蒙版。L5 的 survey.document 必须与已登记的测量文件一致，datum 必须相同。FILM 或 concept 至少有两张登记的不同设计视图实际进入复核。

## 4. 静帧、运镜与视频

用 still、video 分别配置。分辨率为偶数，width 和 height 均在 64 到 4096 之间。spp 为 1 到 4096。Q 档是视觉目标。下表的计算参数可为指定交付规格调整，不能靠采样量或分辨率自动获得相应等级。

| 档位 | 默认宽度和计算 | 新增复核内容 |
| --- | --- | --- |
| Q1 快速预览 | 640，默认 Rust 预览 | 构图、体量、遮挡 |
| Q2 精致展示 | 1280，32 spp 光追 | 穿插、贴图、高光和轮廓 |
| Q3 商业级 | 1920，128 spp 光追 | 真实尺寸下的重点裁切、材质、反射和色彩 |
| Q4 影视级 | 2560，512 spp 光追 | 同一批光线的降噪前后裁切、微表面与高光细节 |

Q3 和 Q4 要指定像素 crop，顺序是左、上、右、下。Q4 生成 before、after 和风格处理后的 crop。平坦区域残差用于诊断，不能代替人工看片。模型的审阅和成片逐项独立。

静帧用 azimuth、elevation、lens 设置相机。视频用 fps 和 keyframes，从 frame 0 起按帧递增，末帧计入时长。每段起始关键帧的 curve 可取 linear、smooth、cut 或 `{"ease":[0.75,0.3]}`。用角度连续值控制环绕方向。移动机位时，显存可保留几何和贴图，每个新视角都重新追光。节点动画限创作版明确列入 freedom 的具名构件。关键帧 nodes、look、pbr 沿用 iterate 的结构，相邻插值帧通道必须匹配。

视频在本机用 FFmpeg 编成 H.264 MP4，FFprobe 复查实际可解码帧数、帧率、格式和分辨率。连续镜头可显式开 temporal，另核对残影。硬切处禁用跨镜头滤波。完全静止的片段须明确 hold。复核正常速度播放、关键帧、切点及最严苛的局部。当前覆盖静态资产运镜和刚体位移、缩放、材质与灯光动画。骨骼、流体、声音和复杂特效合成需另做。

## 5. 修改、复核与交付

- 用 `produce edit.json run2 --previous run1 --verify` 记录变化，写明 changes。原始证据、检查和需求固定。兼容的 Rust 配方在同一进程生成基准与修改版，复用没有变化的构件和材质。相同模型、材质、渲染设置与机位可复用已验证帧。Q4 重做前后对照。结果记录在 production.json，新的审核始终从待审开始。
- 用 master 派生独立创作版，或给新场景指定 `--master 原目录` 和已获授权的 freedom。比较具名构件的实际世界空间三角形，未授权改变或锁定冲突会阻止交付。几何相同不能证明脚本、材料或历史来源相同，另看来源与版本记录。
- 退出码 2 意味着仍需复核。inspection.json 记录有符号偏差和影响范围。先补证或修正几何，再看材质和镜头。依据每张原图、局部对照、实际成片分别填写 observations.json 和 review.json 的副本。禁止批量填通过。
- 以下示例假设已生成 run1/revision。若独立运行 reconstruct，换成实际复原目录。先运行 accept，再用完全相同的输入先检查再打包。仅选成片时，压缩包不附带三维模型。

```powershell
tuligo accept run1/revision observed.json decision.json --json
tuligo deliver run1/revision observed.json --intent intent.json --model run1/model.glb --production run1 --review reviewed.json --check --json
tuligo deliver run1/revision observed.json --intent intent.json --model run1/model.glb --production run1 --review reviewed.json --output approved.zip --json
```

核对 delivered、delivery_allowed、approved_level、approved_products、approved_quality。任何未满足的要求都保留原任务。独立性能测试、未验收预览或视觉上的相似性不能代替正式放行。
