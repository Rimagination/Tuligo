# 更新日志 · Changelog

[简体中文首页](README.md) · [English home](README.en.md) · [首发前的开发历程 / Development history](docs/history.md)

公开版本从 `0.1.0` 开始。Git 标签使用 `v` 前缀，安装包、命令行和插件使用相同的数字版本号。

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
