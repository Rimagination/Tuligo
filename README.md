<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

**简体中文** · [English](./README.en.md)

**让 AI 助手在本地创建、修改和检查三维模型。**<br>
从一句描述、参考图或尺寸表出发，保留可编辑的模型参数，导出 GLB、效果图或动画。

[快速开始](#快速开始) · [案例图库](#案例图库) · [性能实测](./docs/benchmarks/README.md) · [运行条件](#运行条件)

[下载 **0.2.1**](https://github.com/Rimagination/Tuligo/releases/tag/v0.2.1) · [更新日志](./CHANGELOG.md) · [接入 Codex / Qoder](./docs/guides/agent.md) · [Apache-2.0](./LICENSE)

</div>

<div align="center">

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="橙色灯罩、黄铜连接环与青绿底座组成的台灯"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="青釉花盆的纵棱与底部露出的陶土"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="橙色双人沙发、滚边与条纹靠垫"></a>
</p>

复现上图 · [台灯](./examples/README.md#table-lamp) · [青釉花盆](./examples/README.md#glazed-planter) · [织物沙发](./examples/README.md#upholstered-sofa)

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

### 用三条命令建一盏台灯

下载 [Windows x64 便携包](https://github.com/Rimagination/Tuligo/releases/download/v0.2.1/Tuligo-Native-0.2.1-win64.zip)，解压后在含 `tuligo-native.exe` 的目录打开 PowerShell。这个例子只用 CPU，无需 AI 服务、Python 或 Blender。

```powershell
.\tuligo-native.exe model examples/lamp/model.json lamp.glb --json
.\tuligo-native.exe inspect lamp.glb examples/lamp/rules.json audit.json --json
.\tuligo-native.exe preview lamp.glb lamp.png --width 768
```

打开 `lamp.png` 看造型。`lamp.glb` 中的灯罩、连接环和底座可分别选中。`audit.json` 中的 `summary.counts.match` 为 **4**，表示四项检查都通过了。

想试一次改稿，可以复制[模型参数](./examples/lamp/model.json)，把 `Shade` 的 `origin` 第三个数从 `0.220` 改为 `0.225`。换用新文件名再运行，总高从 320 变成 325 毫米，[原来的规则](./examples/lamp/rules.json)会标出 `overall-height` 超差。

[从源码构建 Rust 命令行](./docs/guides/native.md) · [使用 Python SDK](./examples/README.md#table-lamp) · [接入 MCP](./docs/guides/agent.md)

## 案例图库

Tuligo 本地渲染，点击查看原图。

### 覆盆子甜甜圈 · 从设定图到商品特写

> 按设定图做一个甜甜圈。先拍全貌，再拉近看糖霜厚度和面包气孔。

<p align="center">
  <a href="./docs/media/raspberry-donut.jpg"><img src="./docs/media/raspberry-donut.jpg" width="45%" alt="覆盆子糖霜甜甜圈与彩色糖针的商品主图"></a>
  <a href="./docs/media/icing-detail.jpg"><img src="./docs/media/icing-detail.jpg" width="53%" alt="微距镜头下的糖霜边缘、果籽与面包气孔"></a>
</p>

### 天坛祈年殿 · 从三重檐到斗拱

> 按参考照片搭出三层屋檐，再给我一张能看清斗拱和彩画的近景。

<p align="center">
  <a href="./docs/media/qiniandian.jpg"><img src="./docs/media/qiniandian.jpg" width="38%" alt="祈年殿展示模型的蓝色三重檐、金顶和白石台阶"></a>
  <a href="./docs/media/qiniandian-eaves.jpg"><img src="./docs/media/qiniandian-eaves.jpg" width="59%" alt="祈年殿檐下斗拱和蓝绿金色彩画的示意细节"></a>
</p>

### 中意清华环境节能楼 · 多视角展示

> 从庭院上方看两翼的阶梯露台，再绕到背面看入口和窗户的排列。

<p align="center">
  <a href="./docs/media/sieeb-terraces.jpg"><img src="./docs/media/sieeb-terraces.jpg" width="47%" alt="从庭院上方看中意清华环境节能楼的退台与遮阳架"></a>
  <a href="./docs/media/sieeb-entrance.jpg"><img src="./docs/media/sieeb-entrance.jpg" width="50%" alt="西北视角下的蓝色立面、入口和玻璃幕墙"></a>
</p>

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
