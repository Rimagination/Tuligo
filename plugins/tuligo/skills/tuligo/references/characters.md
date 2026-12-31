# 人物与头肩像

先根据用户已有资产和最终用途选路径。下列源码路径均从 Tuligo 仓库根目录解析。

- **成年人体**　用 `guide human --json` 取得内置模板。静态配方给 `model`，完整动作工程给 `rig`。服装、身高、头身比和体型范围见 `native-human.md`。使用原始配方绑定，保留角色名称、服装和动作。改拓扑后不能假定原权重仍然适用。
- **手指与步态**　参考 `guide fingers` 和 `examples/human/grip.json`。先检查 Pose.glb，再看 Rig.glb 动画。脚底复核只说明接地情况，另看抓握、关节和衣物。
- **原创头肩像**　源码示例 `src/tuligo/engine/portrait/examples/lumi/README.md` 使用独立 Rust 工程的 sculpt 功能，按毫米调整五官、发型和服饰。只有渲染任务时，直接用现有的 Lumi.glb 或 Clay.glb。头肩底部开口，没有表情与骨架。
- **特定基模变形**　先查 `guide portrait`。独立程序 `tuligo-portrait` 只能用指定的沈砚原始基模和适配的形状参数。套用参数无需重新拟合。一次性拟合需要已配置的可信校准环境，见 `src/tuligo/engine/portrait/README.md`。不要将此能力用于任意输入 GLB，也不要把单图拟合分数当成身份或尺寸核验。

便携版包含人体生成器。两条人像路径另需相应项目或资产，先核实可用性。
