# Tuligo Native 角色绑定与回放

这条流程用 Rust 处理建模、骨架、权重、动作和 GLB 读写。绑定和姿态检查只需 CPU。Waterframe 实渲需要支持 Vulkan KHR 光追的显卡，导出 MP4 另需 FFmpeg，使用 `film` 时也需 ffprobe。

## 从一个能走路的角色开始

在空目录中运行以下命令。每次换一个新的输出目录。

```powershell
tuligo-native example Walk.json --walk
tuligo-native gait Walk.json Contacts.json --json
tuligo-native rig Walk.json Bound --frame 18 --json
tuligo-native preview Bound/Pose.glb Frame18.png --samples 2
tuligo-native studio Walk.json Study --study --width 480 --spp 4 --json
tuligo-native studio Walk.json Arcade --mp4 --json
```

- `Walk.json` 是可修改的工程。示例是风格化的成年人，含 79 个绑定构件和一组没有绑定的街廊构件。`rig.bindings` 决定每个部件跟随哪些骨骼。`video.gait` 控制行走，`video.keyframes` 控制摄影机和额外的关节表演。
- `Contacts.json` 是步态解算结果，含静止关节世界矩阵、逐帧矩阵和左右脚接触信息。它不包含关键帧中的附加关节动作。见[足部接触与步态](native-gait.md)。
- `Bound/Rig.glb` 含蒙皮、逆绑定矩阵、骨骼层次与动画。`Bound/Pose.glb` 是第 18 帧的静态模型，可用 `inspect`、`preview`、`trace`。`--frame` 从 0 开始。`rig-report.json` 报告骨骼、权重、步态和已配置的鞋底检查。保存时保留工程的 `art` 和纹理素材。渲染时烘焙的程序纹理和镜头灯光不会打进动画文件。
- `studio` 和 `film` 渲染带骨架的场景时自动写出 `Rig.glb`。`Plant.glb` 是当前镜头第一帧的静态底稿。渲染进程只在内存中变形并更新对应网格，不逐帧重建 GLB。`--study` 使用与正片相同的绝对帧和跟拍历史。

## 绑定自己的角色

用内联 `model` 或本地 `glb` 提供静止模型。默认步态骨架以米为单位，Z 向上，面向 +X，左侧为 −Y。与示例的中性站姿、身高、肩宽和鞋底对应后再分配权重。已有的不同骨长可通过 `video.gait.thigh`、`shin` 和 `ankle_height` 校准。输入 GLB 中待绑定的网格需要是有名字的独立根节点，带法线，不能与其他节点共用同一个网格。未匹配的场景部件静止。绑定名写错会报错。

```json
{
  "bindings": {
    "Hat": "head",
    "Jacket": {"chain": ["pelvis", "spine", "chest"], "blend_m": 0.052},
    "Trouser.L": {"chain": ["thigh.L", "shin.L"], "blend_m": 0.092},
    "Laces.*": "foot.L",
    "Figure": {"auto": true, "falloff_m": 0.035}
  },
  "bind_uv_m": 0.19
}
```

以上对象放在 `rig` 字段。按实际部件名选择需要的条目。

| 绑定方式 | 适用情况 |
|---|---|
| 骨骼名 | 眼镜、鞋、头饰等刚性物体，全部顶点只随一根骨骼移动 |
| `chain` | 按父子顺序给出相连的骨骼，`blend_m` 为关节两侧的混合半径，适用于袖子、裤腿和连续躯干 |
| `auto` | 按静止姿态下到骨段的距离分配最多四个权重。可用骨名数组限制候选范围。两手靠近躯干、双腿靠拢等情况容易串权，应逐帧检查 |
| `weights` | 数组与单个图元的顶点顺序一致，每项如 `{"shin.L":0.75,"thigh.L":0.25}`，非负并自动归一化。多图元共用相同规则，顶点数或顺序不同应拆成单独节点 |

默认 17 根骨骼包括 `pelvis`、`spine`、`chest`、`neck`、`head` 和左右成对的 `thigh`、`shin`、`foot`、`upper_arm`、`forearm`、`hand`。左右后缀为 `.L` 和 `.R`。同一部件不能再用 `nodes` 或 `sheets` 叠加移动。

`bind_uv_m` 可选。缺少 UV 的绑定部件会获得静止姿态下的平面投影，配合 `art.pbr.材质名.projection="uv0"` 让布纹跟随动作。已有 UV 保留。平面投影在侧面可能拉伸，复杂服装优先使用原始 UV。

### 动作与检查

- `video.follow_bone` 示例为 `{"name":"pelvis","axes":[1,0,0],"lag_s":0.055}`。摄影机位置和注视点跟随骨骼相对第一帧的位移。仅跟随前进轴能避免头部起伏带来上下抖动。不能同时锁定随风纸张。
- 每个关键帧可以给出 `"joints":{"head":{"rotation_deg":[0,0,15]}}`，旋转角为 XYZ 三个分量，依次绕 X、Y、Z 旋转，`offset_m` 为父坐标系内的附加位移。所有关键帧保持相同关节和通道。附加动作在步态之后生效。
- 使用自定义骨架时，提供 `rig.bones`，例如 `{"root":{"pivot_m":[0,0,0]},"hinge":{"pivot_m":[1,0,0],"parent":"root"}}`。静止关节位置用世界坐标表示。此时省略 `gait`，使用 `joints` 自行编排。需要静止绑定样例时，`rig` 命令也可省略整个 `video`。
- `rig.soles` 示例为 `{"L":["Heel.L","Outsole.L"],"R":["Heel.R","Outsole.R"],"tolerance_m":0.001}`。只在自动行走时使用。`sole_check` 在所有帧上量蒙皮后鞋底相对水平地面的穿透、支撑高度误差，以及相邻支撑帧中同一顶点的水平移动。仅比较连续两帧都离地不超过 0.02 毫米的顶点。没有可比点时滑动量为 null。误差超限时 `rig` 保留诊断并返回 2，渲染前也会拦截。它无法发现衣服相互穿插或鞋与台阶相撞。

## 换机位复用动作

保存为 `Replay.json`。把 `Walk.json` 的 `art` 设置复制过来，可保留相同的材质和布光。

```json
{
  "glb": "Bound/Rig.glb",
  "floor": false,
  "video": {
    "fps": 24, "width": 768, "height": 576,
    "animation": {"index": 0, "speed": 1, "start_s": 0, "loop": false},
    "follow_bone": {"name": "pelvis", "axes": [1,0,0]},
    "keyframes": [
      {"frame": 0, "shot": {"eye_m": [1,-4.6,1.2], "target_m": [0,0,0.9], "lens_mm": 50}},
      {"frame": 95, "shot": {"eye_m": [0,-4.5,1], "target_m": [0,0,0.9], "lens_mm": 50}}
    ]
  }
}
```

使用 `tuligo-native studio Replay.json Replay --mp4`。`animation` 选择已写入 GLB 的动作，不能与新绑定、步态或附加关节运动混用。`film` 多镜头时将 `rig` 放入 `scenes` 的场景中，把 `gait` 或 `animation`、`follow_bone` 和 `keyframes` 放入对应的 `clips`。镜头之间默认重新计时，要接续动作请显式写入 `start_s`。

当前支持单缓冲 GLB 2.0、单套 skin、带法线的三角网格、每顶点最多四个关节、线性混合蒙皮、STEP 和 LINEAR 的关节平移旋转缩放。外部 GLB 要有独立网格、有效绑定矩阵和可识别的节点名。暂未支持 CUBICSPLINE、形态键、压缩扩展、面部表情系统、自动骨架定位或任意地形步态。静态检查需针对导出的 Pose.glb。
