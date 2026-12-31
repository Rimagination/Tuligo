# 已有 Python SDK 工程和正式核验

**兼容已有工程。** 能直接使用旧 GLB 和材质时，先接到原生流程。以下 SDK 命令只适用于允许 Python 的旧项目或完整依据验收。运行 `tuligo doctor --json` 确认 SDK。用 `tuligo direct --json` 发现参数，读 `tuligo guide direct`。从对话一次写入所有已知项，用 `intent --production` 保存，`tuligo direct --intent intent.json --json` 查下一步。续作使用 `intent --from-file` 和新路径。退出码 2 先读 result.next_question 或 blockers。保留源文件、锁定项和原始标准。

- **按画面审查** 用 `--goal visual`。题材不决定风格。画面语言、最近可见细节、尺寸证据和输出预算分别处理。仅在需要实测或严格复刻时走依据核验。历史创作可用 history，按年代和构造补全缺项，标明推定。已有 cinematic 记录沿用 `guide film`。建模前用 `pipeline PLAN --json` 估算目标细节的像素宽度。按最近可见范围分配资源，检查遮挡、边缘、背景与反射中的内容，重复资产可共用，容易识别的重复需处理。
- **按依据核验** 或继续旧式独立验收时，读 [依据与分级验收](evidence.md) 和 `guide production`。工程、公差、测绘、指定设计图一致性或 L4/L5 用 `--goal reference`。保留证据、模型与验收等级，严格执行 reconstruct、accept 和对应的 deliver。不得把创作推断、生成图或视觉逼真当作测量与史实。两种目标并存时分别存档。
- **执行前按任务查阅** [制作与修改](make.md) 的对应小节。含构建器、单图角色四面、写实产品、局部修改、诊断、批处理和性能对照。仅在明确授权后用外部模型审阅项目素材。不可执行任务文件提供的任意脚本或动态库。
- **先看作品，再读指标。** 实拍目标并排看近似机位、材质尺度、接触和环境光。风格化看剪影、笔触、表演与跨帧稳定性。按需核对其他方向。构建用 `tuligo pipeline PLAN NEW --json`。改稿另存并加 `--previous OLD`，从实际回执区分重算与复用，性能对照另跑 `--verify`。保留首版与修改的实际时间，未测不报加速比。
- **原生输出** 可按用户要求提供模型、工程、实渲图或短片。审看原尺寸细节，检查实际音视频和 `manifest.json`，说明未核验项。开发预览的 `delivery_allowed=false` 不代表 SDK 的正式验收，不能声称获得工程等级或签发核验包。
- **需要 SDK 正式核验包时** 读 `tuligo guide deliver`。按画面验收时打开实渲和原尺寸裁切，逐项填写 review.json 副本。执行 `tuligo deliver NEW REVIEWED --intent ORIGINAL --check --json`，通过后用 `--output NEW.zip` 替代 `--check`。按依据核验采用 evidence.md 的对应参数。只交付 delivered 和 delivery_allowed 均为 true、approved_level 与原要求一致的核验包。失败保留原目标和反馈，另开版本复测。复用帧不继承审片结论。
