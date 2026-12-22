# 项目版本与复用

使用 Python 3.11+。`P` 是项目工作副本。tuligo project 检查指纹并登记产物，静帧生成由 tuligo render 执行。二者共用静帧交付记录。

```text
tuligo project P init
tuligo project P plan still
tuligo project P record model --products r01/model.glb --evidence r01/check.json r01/review.md
```

- 新项目将个人 `standard.json` 复制一次到 `P/project.json`，旧项目不自动迁移。按实际工作把每个目标的 inputs 改为真实文件，包括原图、批准的提取结果、生成脚本、外部引用和影响产物的工具版本。每个输入必须非空。不要为凑齐示例文件名创建空文件。路径相对 P 或绝对，产物与证据用 P 内的独立版本路径。一次只写一个台账。

## 静帧的依赖和登记

- `tuligo project P plan still --series run` 可直接核对 tuligo render 的静帧记录、输入与产物，即使没有 project.json 也可运行。返回 unchanged、rescore 或 remeasure，以及每轮是否重用线性图。依赖内容变化或交付损坏时以非零状态停止。该命令仅核对指定版本。对照项目整体目标仍用原有 plan。
- 已有 project.json 且上游就绪时，用 `tuligo project P record still --series run --evidence review/run.md` 直接登记经人工复核的版本。自动带入主图、预览、参数、审核和记录，不重复列文件。仍需提供独立审阅证据。普通 plan 会重新验证该系列。重新评分的旁注单独保存，不自动登记为终稿。
- 工程图纸与说明书按文件摘要核对。此版本不推断变更图纸的含义，也不按构件裁剪检查项。只要工程条件改变，就要完整复测。其他类型的项目继续按各自的目标登记。

- 现成模型只做视觉时，设 `look.depends=[]`，把模型、贴图依赖和实际美术工作文件列入 `look.inputs`。单张广告图改镜头只改 `still` 的输入。镜头共享给视频时将共享参数归入 `look`。纯审查不登记。可增加单体目标，例如 `pump` 和 `basin`，整厂通过 depends 依赖它们，避免局部改动重建所有网格。
- `plan` 返回首个需要处理的目标。补齐、制作、复核、登记后再次查询原目标。`cache_hit=true` 仅说明已声明输入、上游记录、政策、产物与证据未变。系统不会发现漏报的输入，不能验证审美、合规或文件内容的真实性。大文件每次查询会顺序读取，合并同轮操作，不要循环轮询。
- 若依赖中包含名为 `assets.lock.json` 的清单，将按目录核对该次使用的条目与文件。额外目录在 `catalogs` 数组配置。改版使用新目录并替换 inputs 中的路径。视觉模型与几何模型分开保存，材质变化才不会牵连 BIM。
- `record` 仅在当前级别完成并实际查看证据后调用。台账在 `.studio/ledger.json`，保存各目标的最近一次记录，旧版成品与证据另存。禁止把暂定版登记为终稿。新增交付要求时更新对应目标 policy，整体换标准才改 revision。
- 记录独立的冷启动与修订成本。计时从输入就绪到合格交付。模型评测同时报首轮合格率、达到同一门槛所需轮次、人工纠偏次数、回归缺陷、墙钟时间及可得的 token 日志。所有模型使用相同的任务包、允许资产、预算和验收方法。盲测检查答案由评审侧保管。
