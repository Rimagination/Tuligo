<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

**简体中文** · [English](./README.en.md)

**让 AI Agent 把想法变成可编辑的 3D 模型。**<br>
从文字、草图或工程图出发，在本地核对尺寸，渲染产品特写和环绕视频。

[快速开始](#快速开始) · [案例图库](#案例图库) · [性能实测](./docs/benchmarks/README.md) · [运行条件](#运行条件)

[**0.1.0.1** · 更新日志](./CHANGELOG.md) · Python 3.11+ · Rust · Vulkan · [Apache-2.0](./LICENSE)

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="橙色灯罩、黄铜连接环与青绿底座组成的台灯"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="青釉花盆的纵棱与底部露出的陶土"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="橙色双人沙发、滚边与条纹靠垫"></a>
</p>

复现上图 · [台灯](./examples/README.md#table-lamp) · [青釉花盆](./examples/README.md#glazed-planter) · [织物沙发](./examples/README.md#upholstered-sofa)

</div>

## 快速开始

可以直接说「给通勤的人看这把折叠椅收起来有多小，竖屏，保留配色」。也可以只说要改哪一处，例如「画面不动，结尾给动作声留一点空间」。助手先利用已有信息安排小样，遇到会改变结果的分歧再问。参见[短片示例与提示词](src/tuligo/references/storyboard.md)。

有机角色可用截面曲线、随形色块、镜像和曲面附着来建模。`fusion` 可将躯干和四肢融合成一张闭合外皮。使用 [有机建模指南](src/tuligo/references/organic.md) 中的 `tuligo organic`，按固定机位和关键点校形，检查接触与遮挡。

用 `tuligo softbody` 对闭合外皮施加局部按压和褶皱约束，导出加载、保持和回弹各帧。`trace` 支持按材质启用[次表面散射](src/tuligo/references/render.md)，可在相同机位和逆光下对比透光效果。

### 先确定画面目标，再安排镜头

任何模型都可以从 `tuligo direct --json` 读取参数示例、能力边界和下一步。参见[画面目标与镜头计划](src/tuligo/references/direct.md)及[外滩复盘与制作路线](docs/guides/visual-production.md)。

“像当年在街上拍摄，镜头会走到银行门前”对应实拍观感。山水画看留白和层次，卡通角色看剪影、神态和转面。宿主模型结合语境选择风格，记录 `--goal visual --style photo`、`painted` 或 `cartoon` 等组合。模型细节和输出预算分开确定。按图纸、实测或史料逐项核验用 `--goal reference`。旧版 cinematic 项目保留原有约定。

### 创意建模 · 用 AI Agent 设计花盆

[接入 Tuligo](./docs/guides/agent.md) 后，直接描述你想看到的效果。

> 做一只青釉花盆，口沿圆润，底部露出一圈陶土。给我一张能看清釉面纹理的产品照。

模型精细度、风格和画质由你决定。没说清的地方，AI Agent 一次只问一项。

### 精确建模 · 用三条命令核对台灯尺寸

在仓库根目录运行。这个示例用 Python 3.11+ 和 CPU 即可完成，无需 AI 服务。

```sh
python -m pip install -e .
tuligo model examples/lamp/model.json lamp.glb --json
tuligo inspect lamp.glb examples/lamp/rules.json audit.json --json
```

打开 `lamp.glb`，可单独选中灯罩、连接环和底座。查看 `audit.json`，`match: 4` 表示四项尺寸检查全部通过。[查看报告](./examples/lamp/expected.json)

把灯罩抬高 **5 毫米**，总高就会从 320 变成 325 毫米。Tuligo 会标出超差的那一项。[动手试试](./examples/README.md#table-lamp)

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

## 性能实测

从配方生成 GLB，花盆用时 **0.607 秒**，沙发 **0.621 秒**。数据来自首发前的 RTX 4070 Laptop 测试，取预热后多次运行的中位数。[查看建模与完整渲染对比](./docs/benchmarks/README.md)

## 运行条件

- **建模与渲染**　主要处理静态 GLB。[原生工具](./examples/README.md#native-runtime)需要 Rust、Cargo 和链接器。材质生成需要 Vulkan，路径追踪需要显卡支持 Vulkan KHR 光追扩展。
- **导出与验收**　视频编码需要 FFmpeg，完整 glTF 校验需要 Node.js。单张照片无法确定绝对尺寸或背面结构。[分级验收](./src/tuligo/references/deliver.md)通过后才能正式打包。
- **外部服务**　AI Agent 和外部评审可能收费。将项目资料发送给第三方前需获得授权。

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
