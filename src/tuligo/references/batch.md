# Agent 批处理

没有现成机位和材质时先看 `tuligo guide compose`。需要跨版本改稿时，`tuligo batch changed.json --previous run1 --check --json` 会报告 reusable 与 to_render。去掉 --check 并指定新输出目录即可执行。保留上版目录，已验证的相同视角直接引用原图。--resume 只用于同一批次中断后的恢复。

同一静态 GLB 的不同相机共用一份计划。助手从现有相机提取参数，不要求用户手填。以下为 plan.json 示例，路径相对该文件。不同工程分别建立计划。

```json
{
  "scene": "plant.glb", "art": "art.json", "context": "context.json",
  "sun": [306, 29], "width": 1920, "spp": 128,
  "views": {
    "overview": {"shot":"overview.json","width":2560},
    "pool": "pool.json",
    "door": {"shot":{"eye_m":[8,4,3],"target_m":[0,0,1],"lens_mm":38,"height_ratio":0.5625}}
  }
}
```

必填 scene、views。可加 sha256 锁定原模型。机位名使用字母、数字、下划线或短横线。shot 只填相机参数。可省略 art、context、sun。默认 daylight、1280 宽、32 采样。sun 只覆盖太阳方位与仰角。自定义 context 引用同目录的 .bin 文件，省略时可用 no_floor 禁用默认地面。单机位可设置 lighting 为 night。

```powershell
tuligo batch plan.json --check --json
tuligo batch plan.json samples --only overview pool --width 960 --spp 16 --json
tuligo batch plan.json run1 --json
tuligo batch plan.json run1 --status --json
tuligo batch plan.json run1 --resume --json
```

检查模式只读模型清单、输入、构图和预算，不检查 GPU。批次串行执行，共用一次运行环境探测。读 report-*.json 的 frames 获取逐图预览、原图和时间。状态查询不写文件。恢复时沿用相同选择、宽度及采样。只跳过已核实的回执和依赖。未完成机位另建 take，原记录保留。原生程序报错会暂停后续新渲染。参数或依赖改变时另开目录；只改局部机位时用 --only 指定。检查与出图均不授权交付。

## 大报告按需读

```powershell
tuligo --brief check.json reconstruct plan-for-reconstruction.json --check
tuligo brief check.json --section blockers --offset 0 --limit 3 --json
tuligo brief rev1/scan.json --section issues --limit 3 --json
tuligo brief run1/report-000001.json --section frames.pool --json
```

把 --brief 和新的 JSON 文件名放在子命令前。完整回执写入文件，终端保留原退出码、关键判断、问题计数和首个例子。路径已存在时不执行。brief 也能直接读取已有报告。读取成功只表示读取有效，先看 source_ok、decision 和原始失败项。分页每次最多 20 项，长文本会截短。正式复核仍须读完整证据并逐项核查。
