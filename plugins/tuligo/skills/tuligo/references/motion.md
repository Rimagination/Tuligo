# 动画、镜头与声音

从观众会注意到的变化倒推镜头，不预设片长、三幕、写实、炫技、文字、音乐或一镜到底。技术展示只在有用时出现，让对照在同一可辨认的特征上发生。用动作、视线、形状或声音交接前后段。依据动作的蓄力、爆发和停顿决定镜头快慢与音乐密度。无声作品靠画面建立节奏。原生流程按需用 `guide studio --json` 或 `guide film --json` 查看输入，只有使用旧 SDK 时才读 `tuligo guide storyboard`。

复杂或多轮作品由助手保存简短的节奏表。单镜头用 `tuligo-native direct --timeline beats.json --json` 选预演帧，有运镜计划时加 `--video plan.json`，改稿加 `--previous old-beats.json`。多镜头把全片节奏表放进 `film` 工程的 `beats`，表中一段可跨镜头，一个长镜头也可有多段。实际运镜另写关键帧。若旧客户端没有该命令，直接按相同原则排演并说明限制。

只改声音时保留原视频流和时间戳，核对音画同步与末尾。只改画面时保留锁定声轨。改时长时重查后续重音、动作、字幕与尾音。先看未配乐的动作是否成立，再在最终导出文件中连看连听。按要求说明哪些来自三维实渲、生成素材或后期，未实际执行的步骤不算成果。

**多镜头和声音。** 新工程用 `example cut.json --film --json` 写出样例，按需读取文件片段，按题材编排 `scenes`、`clips`、`beats`、`audio`，无需沿用示例风格。用 `film PLAN.json --plan --json` 计算转场重叠和声音落点，`film PLAN.json 新目录 --study --json` 审看关键帧，另用 `film PLAN.json 新目录 --json` 合成并核验 MP4。完整合成需要 FFmpeg 和 ffprobe。仅改混音时加 `--picture-from 旧目录`，保留原画面设置并核对 `rendered_frames=0`。核验时间线后仍要看实际输出并听声画配合。

**人物与动作。** 有 `rig` 和 `gait` 时用 `example walk.json --walk --json` 写出结构。静态角色使用命名部件、骨段平滑混合或明确的逐点权重。先核对静止姿态和鞋底，再用 `rig PROJECT.json 新目录 --frame N --json` 检查关节、实际鞋底高度和滑动。`gait PROJECT.json Contacts.json --json` 提供逐帧接触信息。动作可在 `studio` 和 `film` 复用。回放已绑定的 Rig.glb 用 `animation`，无需重绑。抽查脚跟着地、双支撑、蹬地和摆腿中段，额外检查衣服穿插及纹理滑动。示例仅覆盖平地行走。详见 `native-rig.md` 和 `native-gait.md`。
