# 工程材质与 MaterialCraft

## 复用已烘焙的工程材质

P 是新项目副本。打开 [材质库](../assets/library.html) 了解全部分类。只需已烘焙的资产时只调用 tuligo assets 和 tuligo render。无需联网、生成新贴图或运行图形界面。底层材质来自 [MaterialCraft 0.5.1](https://github.com/storytold/materialcraft/tree/6c107abd18158fc31d986316f3ad6ac323ed809d)。内置图包的授权及共享资源见 [清单](../assets/materialcraft/ATTRIBUTION.md) 和 [NOTICE](../assets/materialcraft/NOTICE)。

```text
tuligo assets 池壁 --verify
tuligo materialcraft find concrete --type pbr --limit 4
tuligo render P --series trial --width 3840 --spp 96 --rounds 3 --audit
```

分别保留工程几何 GLB、机位 shot.json 与表现参数 art.json。下例将模型材料名 C30 映射到 rc，在 art.json 使用已存在的材料槽。移除不存在的槽。运行日志应出现 PBR、槽名、资产 ID 与 GPU 编号。未分配的槽会报错。

```json
{"aliases":{"C30":"rc"},"pbr":{"rc":{"asset":"mat.mc.cast@1","tile_m":9.6,"finish":"formwork","gain":1.0,"normal_scale":0.48,"roughness_mul":1.0,"damp":0.55}}}
```

- pbr 优先于同名 materials 中的常数。基础色按 sRGB 读取，tint 三个线性乘数与总强度 gain 相乘。粗糙度和金属度分别装入线性纹理的 G 和 B 通道。normal_scale 控制 OpenGL 法线强度，切线由 Truvis 根据 UV 重建。tile_m 默认取工程配方的单次覆盖宽度。当前不做高度位移，保留原几何。贴图不写入核验用 GLB。
- 通常用 raw。finish 可选 formwork 以叠加模板缝、拉杆孔和根部湿痕。damp 控制相对地坪的明暗，仅适合板缝与高度尺度匹配的场景。圆筒墙可在该槽填 cylinders 名称数组，按米制包围盒和周长展开整次重复。只用在轴线竖直、同心且圆周完整的独立网格。asphalt 混合内置沥青照片与集料，aggregate 控制颗粒强度。wear 增加轻微低频色差。特效层独立于原生图。mow 与 breeze 是 art.json 顶层的草面修剪纹理和水面扰动。
- 每个系列输出 bindings 与 assets.lock 清单。前者含本机绝对路径，仅用于本次运行，由脚本重建。后者含四张缓存图及依赖哈希。项目选中方案的锁可用作 assets.lock.json，配合项目设置 catalogs。若用户已有锁，保留旧目录并建立新修订。按相同 review 指标比较，允许 pbr.rc.gain 这样的控制路径。没有任何观测可以代替同机位局部审图。

variation 为贴图色差倍率，1 保留原图，0.5 将每个颜色通道与均值的偏差减半。可把不含接缝与栏杆的池壁局部 span 绑定到 pbr.rc.variation。远山按需用 ridge_smooth 在 0 到 1 之间混合地形网格顶点法线。far_mist 为 1580 米以外的雾衰减附加量，默认关闭。典型鸟瞰项目先固定环境和采样，逐项调整，审查结果时同时看细节与整体。

内置 30 份原始 PBR 配方在 256 像素下按基础色、法线、粗糙度和金属度实测。29 份通过文件和基础数值检查。wood_american_cherry 的节点 53 依赖未支持的 motionblur，保留原包、排除出工程库。见 [检测结果](../assets/materialcraft/samples/validation.json)。其余函数、资源和节点图只建立索引。工程库提供 10 个独立材质条目和 30 张附属图。材料 ID 是美术预设，切勿把纹理外观当作构造依据。

## 制作新配方

已安装 CLI 可用 `MATERIALCRAFT_CLI` 指定。未配置时，先找用户本地的注册记录，再查 PATH。生成时默认使用包内 sbs 目录。自定 MATERIALCRAFT_SBS_DIR 时要求内容与已锁索引一致。新版本在单独副本验证。上游图数量不等于合格成品数。库内原材质只做初筛，使用前确认适用场合、法线和尺度。

```powershell
git clone https://github.com/storytold/materialcraft materialcraft-src
git -C materialcraft-src checkout --detach 6c107abd18158fc31d986316f3ad6ac323ed809d
cargo build --release --locked --manifest-path materialcraft-src/Cargo.toml --target-dir mc-target -p materialcraft-cli
tuligo register-materialcraft mc-target/release/materialcraft-cli.exe
tuligo materialcraft export concrete_005 P/probe --size 512
tuligo bake P/staging P/library --recipes P/recipes.json
```

从 [配方](../assets/engineering/recipes.json) 复制需要的单条作为新 JSON 对象，采用唯一新 ID，保留 normal_format=1，使用原图中声明的输入。tuligo bake 另需 Pillow。工作目录缓存按 ID 和输入摘要复用，配方有变就升级 ID。仅将完整且通过尺寸检查的四通道文件登记到新目录。在 shot.json 的 catalogs 数组加入 library/catalog.json，art.json 用新 ID。新库只在本项目内生效。保留 bake.json、export.log，实测贴图的平均值、色差、是否有常量通道、错误纹理和重复周期。材质库中木纹、金属等名称是外观用途，不能代替设计规定的材料牌号。
