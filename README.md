<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

**简体中文** · [English](./README.en.md)

**让 AI 助手在本地创建、修改和检查三维模型。**<br>
从一句描述、参考图或尺寸表出发，保留可编辑的模型参数，导出 GLB、效果图或动画。

[快速开始](#快速开始) · [案例图库](#案例图库) · [性能实测](./docs/benchmarks/README.md) · [运行条件](#运行条件)

[下载 **0.3.0**](https://github.com/Rimagination/Tuligo/releases/tag/v0.3.0) · [更新日志](./CHANGELOG.md) · [接入 AI 助手](./docs/guides/agent.md) · [插件自动更新](./docs/guides/agent.md#auto-update) · [Apache-2.0](./LICENSE)

</div>

<div align="center">

<a href="./examples/six/classics.md"><img src="./examples/six/classics.jpg" width="98%" alt="织物小悟空、银河 SOHO 启发的环庭建筑群、十二瓣青瓷碗、小提琴、赤富士微景和日月星盘"></a>

[六件作品与设计来源](./examples/six/classics.md) · [五种视图](./examples/six/modes.md) · [更多模型](./examples/six/README.md) · [同一模型的六种材质](./examples/six/README.md#materials) · [用 Rust 复现](./examples/six/classics.md#reproduce)

</div>

Tuligo 把形状、部件位置和材质写进可读的 JSON 文件。你可以让 AI 助手改其中一项，也可以直接编辑文件，用命令行重新生成模型。比如把台灯的灯罩抬高 5 毫米，底座和连接环保持原样，再检查整灯是否超高。

## 可以用 Tuligo 做什么

| 想完成的事 | 可以从这里开始 |
| --- | --- |
| 设计产品和家具 | [调整花盆的截面曲线](./examples/README.md#glazed-planter)，给[沙发](./examples/README.md#upholstered-sofa)换面料，用同一机位比较材质。 |
| 搭建建筑和场地 | 按[参考图校准轮廓](./docs/guides/native-fit.md)，换个方向检查比例。也可用 SDK 从场地底图绘制[景观彩平](./src/tuligo/references/landscape.md)。 |
| 按图纸核对尺寸 | 给部件指定尺寸、标高和公差，输出[逐项检查结果](./examples/lamp/expected.json)。需要追溯图纸依据时看[工程指南](./src/tuligo/references/engineering.md)。 |
| 塑造角色 | 用[有机曲面](./docs/guides/native.md)连接躯干与四肢，再做[骨架绑定](./docs/guides/native-rig.md)和[步态检查](./docs/guides/native-gait.md)，导出带动作的 GLB。 |
| 渲染静帧和动画 | 用基于 Rust 和 Vulkan 的 Waterframe 渲染器检查[材质与灯光](./docs/guides/native-materials.md)，输出产品图，或进一步[编排镜头和声音](./docs/guides/native-assembly.md)。 |

## 快速开始

### 和 AI 助手一起设计

[将 Tuligo 接入 Codex 或 Qoder](./docs/guides/agent.md)，描述想要的结果和要保留的部分。例如先试一个造型，再改一次。

> 做一只青釉花盆，口沿圆润，底部露出一圈陶土。给我可编辑的模型和一张能看清釉面的产品图。

> 把盆身改得矮一点，保持口径、釉色和机位不变。把两版放在一起比较。

要按尺寸制作，请提供单位和公差。按照片创作时，可以让助手标出推定的部分。单张照片通常无法确定绝对尺寸和背面结构。

### 让多个 Agent 共用最新版技能

下载 [tuligo-update.py](https://github.com/Rimagination/Tuligo/releases/latest/download/tuligo-update.py)，用 Python 3.11+ 运行一次 `python tuligo-update.py enable`。它把通用 Skill 安装到 `~/.agents/skills/tuligo`，每天检查正式版。让支持本地 Skill 的助手加载此目录，也可[指定其他目录、改为手动更新或关闭](./docs/guides/agent.md#auto-update)。引擎单独安装。

### 用三条命令建一盏台灯

下载 [Windows x64 便携包](https://github.com/Rimagination/Tuligo/releases/download/v0.3.0/Tuligo-Native-0.3.0-win64.zip)，解压后在含 `tuligo-native.exe` 的目录打开 PowerShell。这个例子只用 CPU，无需 AI 服务、Python 或 Blender。

```powershell
.\tuligo-native.exe model examples/lamp/model.json lamp.glb --json
.\tuligo-native.exe inspect lamp.glb examples/lamp/rules.json audit.json --json
.\tuligo-native.exe preview lamp.glb lamp.png --width 768
```

打开 `lamp.png` 看造型。`lamp.glb` 中的灯罩、连接环和底座可分别选中。`audit.json` 中的 `summary.counts.match` 为 **4**，表示四项检查都通过了。

想试一次改稿，可以复制[模型参数](./examples/lamp/model.json)，把 `Shade` 的 `origin` 第三个数从 `0.220` 改为 `0.225`。换用新文件名再运行，总高从 320 变成 325 毫米，[原来的规则](./examples/lamp/rules.json)会标出 `overall-height` 超差。

让 AI 接手时，先用 `guide studio --json` 查询参数。大任务可在原命令末尾追加 `--check --brief`，在 CPU 上查看核验结果和预估采样量。确认后去掉 `--check` 才会出图。

[从源码构建 Rust 命令行](./docs/guides/native.md) · [使用 Python SDK](./examples/README.md#table-lamp) · [接入 MCP](./docs/guides/agent.md)

## 案例图库

点击图片查看大图。

### 同一模型，五种视图

从左到右依次为**线框、灰模、白模、材质、写实**。每行固定模型和机位。沿第二行的连桥看网格如何转弯，再看桥底的阴影和玻璃反射。

[![环庭鸟瞰、广场和小行者的五种视图](./examples/six/modes.jpg)](./examples/six/modes.md)

用 `studio` 或 `trace` 加 `--mode all`，每个机位都会生成一张对比图和五张原图。[查看六个模型的对比与复现命令](./examples/six/modes.md)

### 同一只小熊猫，六种材质

固定模型、灯光与机位。上排是亚麻织物、胡桃木纹和青釉，下排是斑点陶、铜色金属和镜面银色金属。观察额头的高光和尾巴上的纹理。

[![小熊猫材质对照](./examples/six/materials.jpg)](./examples/six/README.md#materials)

### 家居产品 · 台灯、青釉花盆与织物沙发

<div align="center">

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="橙色灯罩、黄铜连接环与青绿底座组成的台灯"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="青釉花盆的纵棱与底部露出的陶土"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="橙色双人沙发、滚边与条纹靠垫"></a>
</p>

复现上图 · [台灯](./examples/README.md#table-lamp) · [青釉花盆](./examples/README.md#glazed-planter) · [织物沙发](./examples/README.md#upholstered-sofa)

</div>

### 覆盆子甜甜圈 · 从设定图到商品特写

> 按设定图做一个甜甜圈。先拍全貌，再拉近看糖霜厚度和面包气孔。

<p align="center">
  <a href="./docs/media/raspberry-donut.jpg"><img src="./docs/media/raspberry-donut.jpg" width="45%" alt="覆盆子糖霜甜甜圈与彩色糖针的商品主图"></a>
  <a href="./docs/media/icing-detail.jpg"><img src="./docs/media/icing-detail.jpg" width="53%" alt="微距镜头下的糖霜边缘、果籽与面包气孔"></a>
</p>

### 中意清华环境节能楼 · 从退台到中庭

> 从南侧俯瞰两翼的退台和光伏挑棚，到中庭池边看水面倒影，再从雕塑《源》前仰看北侧的蓝色幕墙。

<p align="center">
  <a href="./docs/media/sieeb-terraces.webp"><img src="./docs/media/sieeb-terraces.webp" width="98%" alt="从南侧俯瞰中意清华环境节能楼，两翼的光伏挑棚和绿化露台环抱下沉庭院"></a><br>
  <a href="./docs/media/sieeb-courtyard.webp"><img src="./docs/media/sieeb-courtyard.webp" width="44.2%" alt="中庭下沉水池，折形池岸旁的草木、睡莲和远处的阶梯叠水"></a>
  <a href="./docs/media/sieeb-north.webp"><img src="./docs/media/sieeb-north.webp" width="52.8%" alt="从北广场的雕塑《源》前仰看玻璃门厅和蓝色幕墙"></a>
</p>

**三张效果图均由 Tuligo 的原生渲染器 Waterframe 输出。** 我们沿用已有的 GLB 模型和配景，参考实拍照片设置机位，调整幕墙反射、水面波纹和叶片透光。庭院布局和入口细节部分为推定。

### 圆明园大水法 · 历史复原研究

> 从正面看双塔和喷泉，再从正上方看逐鹿池与石龛的位置关系。

<p align="center">
  <a href="./docs/media/dashuifa-front.jpg"><img src="./docs/media/dashuifa-front.jpg" width="56%" alt="大水法研究模型正面的喷泉、双塔与石龛"></a>
  <a href="./docs/media/dashuifa-plan.jpg"><img src="./docs/media/dashuifa-plan.jpg" width="41%" alt="大水法俯视图中的逐鹿池、石龛和两座水塔"></a>
</p>

这版研究草稿中的喷泉水路仍属推定，尚未通过 L4 高保真复原验收。

### 上海外滩十二号 · 汇丰银行

**这支 68 秒的短片由 Tuligo 的 Waterframe 渲染。** 一张报纸从船上卷起，擦过街边的积水。等它从镜头前滑落，纸上的建筑和眼前的建筑对上了。

<p align="center">
  <a href="https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4"><img src="./docs/media/hsbc-bund-12.webp" width="800" alt="《上海外滩十二号》无声片段，白模组装、铜狮材质、报纸飞行与江面全景。点击下载有声完整版"></a>
</p>

**[下载有声完整版 · MP4 · 68 秒 · 210 MiB](https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4)**　[制作复盘](./docs/guides/visual-production.md) · [水面、布光与调色](./docs/guides/filmgrade.zh-CN.md)

这是基于照片和历史线索的艺术重建，缺失尺寸含推定。影片由 Codex 配合 Tuligo 和项目脚本制作，配乐及部分音效由 Sound 生成，最终用 FFmpeg 封装。Tuligo 使用了[开源组件和素材](./THIRD_PARTY.md)。

## 性能实测

从配方生成 GLB，花盆用时 **0.607 秒**，沙发 **0.621 秒**。数据来自首发前的 RTX 4070 Laptop 测试，取预热后多次运行的中位数。[查看建模与完整渲染对比](./docs/benchmarks/README.md)

## 运行条件

- **Rust 原生预览版**　`tuligo-native` 支持 CPU 建模、尺寸检查、轮廓拟合、绑定和预览。便携包可直接运行。从源码构建需要 Rust、Cargo 和链接器。
- **光追和视频**　Waterframe 光追需要支持 Vulkan KHR 光追扩展的显卡与驱动。合成 MP4 另需 FFmpeg 和 ffprobe。
- **Python SDK**　`tuligo` 需要 Python 3.11 或更高版本，另提供[批处理](./docs/guides/workflows.zh-CN.md)、[软体变形](./src/tuligo/references/organic.md)和[分级验收](./src/tuligo/references/deliver.md)。完整 glTF 校验需要 Node.js。
- **外部服务**　AI 助手和外部评审可能收费。将项目资料发送给第三方前需获得授权。

## 进阶指南

[精确与创意建模](./src/tuligo/references/production.md) · [按图复原](./src/tuligo/references/fidelity.md) · [增量改稿](./src/tuligo/references/iterate.md) · [批量出图](./docs/guides/workflows.zh-CN.md) · [Python API](./src/tuligo/api.py)

[贡献与反馈](./CONTRIBUTING.md) · [Apache-2.0](./LICENSE) · [第三方许可与署名](./THIRD_PARTY.md)

## 作者名片

<p align="center">
  <a href="https://raw.githubusercontent.com/Rimagination/easygee/main/assets/readme/author-card.webp">
    <img src="https://raw.githubusercontent.com/Rimagination/easygee/main/assets/readme/author-card.webp" width="800" alt="作者 Rimagination 的 GitHub 主页与联系二维码">
  </a>
</p>

## Star History

<p align="center">
  <a href="https://www.star-history.com/?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left&amp;theme=dark">
      <img src="https://api.star-history.com/svg?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left&amp;theme=light" width="720" alt="Rimagination/Tuligo 的 GitHub 星标变化">
    </picture>
  </a>
  <br>
  <a href="https://www.star-history.com/?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left">查看交互曲线</a>
</p>
