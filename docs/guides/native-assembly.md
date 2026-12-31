# 用 Tuligo Native 剪片与混音

`film` 把 Waterframe 渲染的镜头、已有视频、图片和连续 PNG 排在同一条时间线上。Rust 计算每个镜头的位置、转场重叠和音轨采样点，再调用本机 FFmpeg 编码，用 ffprobe 核对成片。计划文件不需要 Python 或 Blender。完整合成需在 PATH 中提供 FFmpeg 和 ffprobe，建议使用带 libx264 的 FFmpeg 8。本机核对版本为 8.1.1。

## 先跑一条无声样片

把下列内容保存到仓库根目录的 `cut.json`。两个素材都随仓库提供，只用 CPU 即可完成。文件路径相对于计划文件所在目录。

```json
{
  "width": 960, "height": 540, "fps": 24,
  "clips": [
    {"source": "docs/benchmarks/planter-hero-views.png", "frames": 48},
    {"source": "docs/benchmarks/planter-macro-detail.png", "frames": 54,
     "transition": {"type": "fade", "frames": 6}}
  ]
}
```

```powershell
tuligo-native film cut.json --plan --json
tuligo-native film cut.json take-01 --json
```

`--plan` 只检查计划，不读取媒体、不渲染。第二条命令在新目录中生成 `film.mp4`。第一镜占第 0 到 47 帧，第二镜从第 42 帧起，前 6 帧与第一镜叠化。成片有 96 帧，正好 4 秒。判断节拍和标记音效时，使用 `--plan` 报告的 `start_frame` 和 `end_frame`，所有结束帧均为排他上界。

## 在同一时间线上安排素材与 3D 镜头

- `source` 可以是 PNG、JPEG、MP4、MOV、M4V、MKV、WebM、AVI 或以 `000000.png` 起连续编号的目录。必须给出 `frames`。静帧保持指定长度。视频先统一到成片帧率，再从 `in_frame` 开始取帧，默认从 0 开始。片段过短或序列缺帧会报错。
- `fit` 默认 `contain`，保留整张画面，空白区域填黑。选 `cover` 可等比放大并居中裁掉超出的部分。
- 也可以在顶层 `scenes` 中定义模型，给镜头提供 `scene` 和 `keyframes`。例如有 `"scenes": {"lamp": {"glb": "lamp.glb"}}` 时，可插入 `{"scene":"lamp","keyframes":[{"frame":0,"azimuth":-48,"curve":"smooth"},{"frame":47,"azimuth":-15}]}`。该镜头长 48 帧，需要 Vulkan 光追设备。用 `film cut.json study-01 --study` 试拍 3D 镜头，确认机位后再合成。详见[原生建模与镜头说明](native.md)。
- 转场写在进入的镜头上。省略或填 `"cut"` 表示直切。支持 `fade`、`dissolve`、`fadeblack`、`fadewhite`、`wipeleft`、`wiperight`、`slideleft` 和 `slideright`。首镜从第 0 帧开始。每个镜头扣除两端重叠后，至少需要保留一帧独立画面。一次转场最长 60 秒。
- 单片支持 1 至 64 个镜头，最多 100000 帧，帧率为 1 至 120 的整数。H.264 输出宽高都要是偶数。使用可信的本地媒体，不能填网络地址、播放列表、命令或自定义滤镜。

## 把声音落到动作上

视频原声默认静音。只有一条音轨时，顶层可写 `"audio": "audio/score.wav"` 或一个音轨对象。要在上面 4 秒样片的叠化前两帧引入音效，可在顶层加以下字段。请使用自己可用的本地音源，示例文件不随项目提供。

```json
{
  "audio": [
    {"source": "audio/score.wav", "start_frame": 0, "end_frame": 96,
     "gain_db": -5, "fade_in_frames": 4, "fade_out_frames": 12},
    {"source": "audio/air.wav", "start_frame": 40, "in_frame": 2,
     "end_frame": 58, "gain_db": -9, "fade_in_frames": 2, "fade_out_frames": 5}
  ]
}
```

| 参数 | 单位和默认值 |
|---|---|
| `source` | 本地音频或视频文件，读取第一条音轨。支持 WAV、AIFF、MP3、FLAC、AAC、M4A、Ogg、Opus 及上述视频容器 |
| `start_frame` | 从成片第几帧进入，默认 0 |
| `end_frame` | 从成片这一帧起不再播放。指定时要求素材足够长。省略时取音源自然结束与片尾中较早者 |
| `in_frame` | 跳过音源开头的帧数，按成片帧率计算，默认 0 |
| `fade_in_frames`、`fade_out_frames` | 每条音轨自己的淡入、淡出帧数，默认 0。两者之和不能超过可播放时间 |
| `gain_db` | 混合前增益，默认 0 dB，可用范围为 −96 到 +24 dB |

同一素材可以多次进入。需要视频原声时，把该文件也列在 `audio` 中，按剪辑结果对齐起止帧和素材入点。单片最多 128 条音轨。混音按绝对帧位置换算为 48 kHz 采样点，保持各轨相对增益，使用带延迟补偿的限幅器，片尾不足部分补静音，再编码为双声道 AAC。精确对点建议用 WAV，部分压缩素材的时长元数据包含编码器填充。

## 只换声音，保留原画面

复制 `cut.json` 为同目录的 `mix.json`，只改 `audio` 和相应的 `beats`。使用上一版完整输出目录作为画面来源，另建输出目录。

```powershell
tuligo-native film mix.json take-02 --picture-from take-01 --json
```

程序核对原计划、清单及影片摘要，直接复制视频码流并校验时间基准、起点和时长。旧声音会被新混音替换，省略 `audio` 即可得到无声版。改了机位、转场或分辨率时需要重新制作画面。

## 核对交付

`timeline.json` 记录镜头区间和音轨采样点，`edit.ffgraph` 是 Rust 生成的滤镜图，纯视频复制时可省略。`manifest.json` 中的 `verified` 记录成片的编码格式、画幅、帧率、帧数及音视频时长是否符合计划。放映前仍要试听音量、检查转场两侧和关键动作。技术核对不代表已完成人工审片。
