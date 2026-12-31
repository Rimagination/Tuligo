---
name: tuligo
description: 用 Tuligo 建模、改件、检查装配与渲染。支持 GLB、人体和人像、树木、城市、OSM、Cesium、材质、照片拟合、动画、EXR 后期及性能诊断。3D modeling, rendering and editing.
---

# Tuligo

先确认用户要的交付物、已有输入和必须保持的部分。只问会改变方向的问题。续作沿用原机位、单位和已确认参数，保留原件。只要建议时直接回答。

## 只查询当前任务

插件不含引擎。用用户指定的程序。在 Tuligo 源码仓库开发时优先用本项目构建的 `dist/native/tuligo-native.exe`，其他环境用已配置的 `tuligo-native`。后续固定同一路径。

1. 已知任务直接运行 `tuligo-native guide TASK --json`。不确定才用 `guide --json` 查索引。MCP 可调用 `tuligo_guide`，输入 `{"topic":"city"}` 或 `{}`。MCP 只处理内联数据，磁盘读写和渲染走本机 CLI。
2. 任务名用于查询。执行 `result.argv` 里的实际命令，保留参数边界并替换示例路径。新建时按需写出 `input` 或用 `example_argv` 生成样例。已有工程修改副本，输出用新路径。只选需要的步骤。`related` 是相关主题。`external` 需另核实程序与前提。
3. `--brief` 已返回 JSON。先看 `ok`、结果路径和核验状态。失败看 `error`、`hint`，退出 2 查看未通过项，保留原标准。只在需要时读 `report` 文件或用 `--json` 获取完整结果。不要为了拿长报告重复渲染。旧版不识别 guide 时才用 `doctor --json` 核对能力，并改用 `--json`。

大场景、批量或动画首次运行时，若任务返回 `preflight_flag`，可用原参数追加 `--check --brief` 检查输入、帧数与 `pixel_samples`。结果含 `checked_only` 时没有生成文件。需执行时去掉 `--check`。预检不支持联合 `--bake`。MCP 的模型和绑定工具可传 `"brief":true`。退出 2 或 `isError` 时查看 `issues`、`assembly`、`sole_check` 或 `inspection`，保留原核验要求。

| 目标 | TASK |
| --- | --- |
| 建模、融合、改件、连续修改、减面 | model、fusion、edit、session、mesh |
| 尺寸、装配、CPU 预览、五种展示图 | inspect、assembly、preview、modes |
| 人体、头肩像、手指、骨架、步态 | human、portrait、fingers、rig、gait |
| 单树、城区或瓦片、门窗洞口、城市实渲 | tree、geo、openings、city |
| 投影、烘焙、光学材质、参考拟合 | project、bake、materials、fit |
| 光追、同场景多机位、跨项目批量 | trace、views、batch |
| EXR、重新显影、性能采集、离线诊断 | exr、develop、profile、diagnose |
| 纸张风场、动画、单场景、多镜头剪辑 | paper、animate、studio、film |

## 按需深入

- 城市只导出要求的格式。保留 OSM 与高程来源，区分实测和推断。改灯光时可复用旧模型。细节见引擎旁的 `native-geo.md`。
- 人体、专用脸型和原创头肩像各有输入限制，见 [人物](references/characters.md)。性能优化先读已有记录。只改曝光时优先复用已保存的 EXR。
- 原创建模默认同时展示一张摄影光影预览，明确只要白模、工程图、不要图或严格复原时尊重原要求。造型、材质、拟合与同机位比较见 [画面](references/visual.md)。
- 动画、宣传片和声音按 [镜头与动作](references/motion.md) 执行。先试最难的动作，最终按原速检查音画。
- 已有 Python 工程、正式验收包或精确测绘按 [SDK 与核验](references/sdk.md) 执行。原生预览不等于正式核验。看过实际输出再说明效果、假设与未核验项。
- 保持用户约定的工具链。未指定时不启动 Blender 或借用其库，不执行素材附带的脚本或动态库。外部审阅需明确授权。
