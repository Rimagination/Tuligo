# 从画面目标到镜头计划

宣传片、动画和已有片段的局部修改先看 [声画编排与试拍](storyboard.md) 或运行 `tuligo guide storyboard`。只做分镜、剪辑或声音时可独立使用 `tuligo direct --timeline beats.json --json`。不要为了得到节奏表先新建模型。

第一次调用先读 `tuligo direct --json`。它返回可用目标、风格代码、参数示例和下一步。宿主模型负责理解原话、图片、上下文和创作自由度。工具负责执行、记录和复核。不要从“城市”“动物”“山水”推断唯一风格，也不要让用户回答工具名或逐项填写参数。

## 最先确定的事

用一句话写出观众看到什么、凭什么判断做得好。用户有明确要求就沿用。若未指定，根据任务自主提出合适的视觉方向，说明推断。只有会实质改变作品的歧义需要追问。连续项目用 `intent --from-file` 继承选择，保留原文件。解释用户意图时要区别“必须准确的尺寸”和“看起来应该有这么大”。

| 画面目标 | 适用的操作 | 先看哪处 |
|---|---|---|
| 实拍观感 | `--goal visual --style photo` | 取景和透视、环境反射、遮挡与光照、材料成因、比例线索 |
| 卡通造型 | `--goal visual --style cartoon` | 剪影、比例、神态、接触、色块。角色可读 `guide character` 和 `guide organic` |
| 手绘山水 | `--goal visual --style painted --direction "浓墨近景，远山留白"` | 留白、用笔、远近虚实、运动时的稳定性。现有基础图像处理不能独立完成水墨画 |
| 代码演示 | 纯二维优先原生排版、矢量和时间轴工具。需要三维画面才接入 Tuligo | 字形、行位、阅读时间、执行顺序与真实代码行为。这里的 `custom` 只记录方向 |
| 依据核验 | `--goal reference` 和适合的 branch | 原始证据、尺寸、测量基准和允许误差，见 `guide production` |

把叙事、建模细节和渲染预算分开。比如卡通角色可以做特写，照片风格也可以先做简单的体量试验。按镜头审查时 L1–L3 和 FILM 表示模型细节要求，FILM 适用于特写资产。Q1–Q4 表示成片采样和技术复核范围。只有模型时不要填 Q 档。已保存的 `cinematic` 项目保留原意图、版本和审查要求。新项目优先显式传 `visual` 或 `reference`，旧版自动词义判断仅用于兼容。

## 先试机位

下面是可运行的计划示例，没有模型也可以执行。示例里给定了近景、宽度和风格，实际项目按原话和场景调整。新路径防止覆盖工作记录。

```powershell
tuligo intent "老车站，从沿街全景看到檐下售票窗特写，像实拍" --production --goal visual --style photo --branch history --level FILM --view macro --product still --quality Q3 --focus "木窗磨损和玻璃反光" --output intent.json --json
tuligo direct --intent intent.json --span-m 42 --target-m 0 0 8 --detail-m 2 0 1.6 --output shots.json --json
tuligo pipeline shots.json --json
```

`--span-m` 是全景在目标平面覆盖的宽度，单位米。两个目标点按 X、Y、Z 给出，Z 向上。初稿使用 36 mm 传感器和 50 mm 镜头，从负 Y 方向拍向目标，细节镜头画宽为全景的五分之一，环视时附反面。这个假设适合试拍，未检查遮挡和构图。请按实景或分镜调整 eye_m、target_m、lens_mm 和 crop。根据真实或推定大小填入各视图的 details_mm，预检将给出目标平面上的像素宽度。特征落到一像素以下时，先试不同构图或材质表达。需要移动到近处时保留相应几何。

1. 用 `tuligo pipeline --json` 查实际构建器，整合为新文件 plan.json，加入一个场景来源、sources 和必要锁定项，历史题材附 period。导入现有资产可用 scene 指向静态 GLB。摄影机预案中 detail 默认仅供内部复核，交付额外静帧须在有 still 产品时显式设 deliver。视频还需独立的 video 设置，见 `guide production`。静帧机位列表不会自动变成连续运镜。
2. 执行 `tuligo pipeline plan.json --json` 预检，再用 `tuligo pipeline plan.json v1 --json` 构建。避免只看正面。先用小样定空间、表演和转场，再对可见区域分配资源。保持源文件不变，修改写入新计划，用 `tuligo pipeline plan2.json v2 --previous v1 --json` 迭代。
3. 同一场景并排比较参考、旧版复拍、新版。只改一个变量的实验才适合归因。遇到风格化任务，参考可来自设定和构图意图。检查完整画面和裁切，优先改最显眼的偏差，逐镜写出仍有的不足。视频还要核对播放、切点、遮挡、闪烁和运动稳定性。
4. 读取新版本的 pipeline.json、review.json 和 blockers。复用帧可通过 outcome 中的 reused_from 和 reused_frames 核查。未识别设备或依赖、改动采样或裁切、旧镜头未通过技术检查时会重新渲染。对照测试用同一个 parent 加 `--verify` 强制重新生成这组静帧。每个版本独立填写审片副本，不沿用判定。按 `guide deliver` 核验归档。技术检查和风格判断分别报告。

## 返回值

命令带 `--json` 时读外层 result。next_argv 是供宿主补齐的参数数组，尖括号中的值需要填写。不要将用户输入拼接成 shell 命令。退出码 2 时先读 next_question 或 blockers。stage 为 shot_plan 时只生成了计划，delivery_allowed 仍为 false。只读状态无需重复构建。
