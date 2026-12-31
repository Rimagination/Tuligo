# Tuligo Human 人物建模

使用内置的成年人体模板生成静态 GLB，沿用 Tuligo 的渲染、编辑和步态工具。角色沿局部 +X 方向前进，Z 向上，单位米。无需安装 MakeHuman、Bevy、Python 或外部模型。

## 开始使用

在项目根目录执行，输出路径需为新文件或新目录。

```powershell
$exe = ".\dist\native\tuligo-native.exe"
& $exe example --human person.json --json
& $exe model examples/human/model.json person.glb --json
& $exe rig person.json walk-take --frame 10 --json
& $exe rig examples/human/grip.json hand-take --frame 12 --json
```

`model` 接受[建模配方](../../examples/human/model.json)，`rig` 接受完整工程，工程的 `model` 字段即建模配方。内置 `--human` 示例隐藏帽子、墨镜和胡须。原来的 `--walk` 示例仍然可用。使用 `rig` 生成的 `Rig.glb` 包含骨骼、权重和动画，`Pose.glb` 是选定单帧。使用 `edit` 时读取静态 GLB。当前版本仅在原始人体配方上自动绑定，不为任意改过拓扑的 GLB 自动转移权重。

## 参数

将以下对象作为建模配方，可得到紧身运动装、赤脚的角色。

```json
{
  "metres_per_unit": 1,
  "human": {
    "height_m": 1.95,
    "heads": 7.5,
    "build": 1.1,
    "outfit": "sport",
    "background": false
  }
}
```

- `height_m` 范围 1.45 到 2.12，默认 1.78，按头顶高度计算，不含礼帽。仅按成年比例调节。
- `heads` 范围 6.65 到 8.05，默认 7.12。用固定头顶锚点调节相对头部大小，数值越大，头部越小。
- `build` 范围 0.86 到 1.18，默认 1。主要控制上身横向宽度、躯干厚度和手臂间距。双腿和鞋保持原有步态间距。
- `outfit` 为 `suit` 或 `sport`。默认西装沿用原示例的西装、长裤和皮鞋，隐藏衣内网格。运动装模式用同一连续表面分配不透明的训练上衣和长裤，保留双手和双脚的全部表面。
- `gloves` 切换手套材质，西装默认开启。布尔值 `accessories` 同时开启礼帽、墨镜与胡须。`background` 控制原场景布景。后两项默认关闭。
- 可在外层 `materials` 字段替换 `Skin`、`Hair`、`Lips`、`Iris`、`Suit` 等命名材质，例如 `{"Iris":{"color":[0.08,0.036,0.018],"roughness":0.22}}`。

## 手指和步态

完整工程设置 `"rig":{"human":true}`。17 根主骨骼加每手 15 根指骨，共 47 根。命名为 `finger2-1.L`，数字 1 至 5 从拇指排到小指，短横线后为从掌侧到指尖的第 1 至 3 节，后缀是步态系统的左右侧。用 `video.keyframes[].joints` 给出相对父关节的旋转，起末帧必须给出同一组通道。[屈指样例](../../examples/human/grip.json) 让左手四指独立于腕部弯曲，未求解抓物接触。

使用 `video.gait` 时，步态参数按照 1.78 米的基准人物编排。实际位移、步长和速度按身高同比缩放，步频和时间不变。裤腿与鞋使用既有步态，运动装从模板脚底取样求接触轮廓。请勿同时传入自定义腿长、脚踝高度或鞋底轮廓。检查报告中的 `sole_check` 使用实际蒙皮顶点，默认容差 1 毫米。该项不检查手指碰撞、衣物穿插或面部表情。眼球、眉毛和唇线为静态造型，未加入眨眼和口型通道。

## 来源与复现

标准网格和骨骼数据取自 [MakeHuman II 的固定版本](https://github.com/makehumancommunity/makehuman2/tree/4f00e666181d086b9e5717eb222e6388a7631920/data)，数据声明为 CC0。将 `base/hm08/base.obj`、`rigs/hm08/default.mhskel`、`rigs/hm08/default_weights.mhw` 放到同一目录。在仓库根目录用已有 Python 和 NumPy 运行 `python scripts/bake-human.py 目录`，脚本会验证三个源文件的 SHA-256，重建随程序编译的 `hm08.zlib`。只在重新制作模板时需要此步骤。

从源网格提取身体组，重定位到当前步态静止姿势，合并躯干和扭转骨，保留手指，按顶点保留最多四个权重并在绑定时归一化。原始 13,380 个顶点沿发际线切分后为 13,510 个，27,016 个三角面。颜色分区之前累积共享法线。未引入 Bevy 运行时或 SMPL 模型权重。

## 对照实测

用 `python experiments/native_human.py --out human-results` 可重新生成对比页、模型和[计时记录](../benchmarks/native-human.json)。测试在 Ryzen 7 8845H 和 RTX 4070 Laptop 上运行，使用 Rust release，6 个 Rayon 线程，640 × 512，每像素 64 次采样。使用同一新版引擎分别执行旧人物和新人物配方，交替次序共三轮，记录墙钟中位数。

| 项目 | 原版 | 新版 |
|---|---:|---:|
| 含布景的静态场景三角面 | 45,876 | 63,252 |
| 骨骼数 | 17 | 47 |
| 生成静态 GLB | 52.45 ms | 108.60 ms |
| 生成、绑定并导出 96 帧 | 364.30 ms | 400.25 ms |
| 常驻修改西装宽度 | 1.27 ms | 1.28 ms |
| 单帧光追 | 1,768.32 ms | 1,746.11 ms |

静态建模、绑定和光追分别使用独立进程，均含启动与文件读写。常驻修改为三轮各五次调整 `Jacket`，含通信，不含导出。这项只检查现有编辑路径。渲染时间差异小，三轮不能证明渲染速度提升。角色行走与运动装赤脚各检查 96 帧，均通过脚底接触验证。
