# 从经典形象出发 / Six variations on familiar forms

每件作品由 Tuligo 原生建模和渲染。同一作品的不同机位共用一个模型，点击图片可查看 1600 × 1200 的大图。参考链接用于说明设计来源，形状、比例和配色均为创作设定。没有导入参考对象的网格或贴图。

All views of each design share one model built and rendered with Tuligo Native. The linked sources informed the designs. Geometry and materials were authored locally. These are interpretations with illustrative dimensions.

[生成工程 / Reproduce](#reproduce)

## 01　小行者 / Little Pilgrim

[《西游记》第三回](https://zh.wikisource.org/zh/%E8%A5%BF%E9%81%8A%E8%A8%98/%E7%AC%AC003%E5%9B%9E) · [pilgrim.rs](./src/pilgrim.rs)

<p align="center">
  <a href="./media/pilgrim-0.jpg"><img src="./media/pilgrim-0.jpg" width="49%" alt="小行者主视角 / Little Pilgrim"></a>
  <a href="./media/pilgrim-1.jpg"><img src="./media/pilgrim-1.jpg" width="49%" alt="小行者第二机位 / Little Pilgrim, alternate view"></a>
</p>

借用原著里两端箍金的铁棒，配上卷尾、双卷眉箍和迎风的红巾。脸型和衣服从曲面搭起。靠近看，布面的经纬和眼睛上的高光来自不同材质。

The staff comes from Journey to the West. A curled tail, twin spirals on the headband and a woven scarf give this toy its own silhouette.

## 02　环庭 / Interlocking Courts

[银河 SOHO · Zaha Hadid Architects / ArchDaily](https://www.archdaily.com/287571/galaxy-soho-zaha-hadid-architects) · [俯视参考 / Roof plan](https://www.designboom.com/architecture/zaha-hadid-galaxy-soho-chaoyangmen-soho-now-under-construction/) · [中庭参考 / Courtyard](https://www.archilovers.com/projects/68618/the-galaxy-soho.html) · [atrium.rs](./src/atrium.rs)

<p align="center">
  <a href="./media/atrium-0.jpg"><img src="./media/atrium-0.jpg" width="49%" alt="环庭鸟瞰 / Aerial view"></a>
  <a href="./media/atrium-1.jpg"><img src="./media/atrium-1.jpg" width="49%" alt="步行广场与双层连桥 / Bridges from the plaza"></a>
  <a href="./media/atrium-2.jpg"><img src="./media/atrium-2.jpg" width="49%" alt="四个采光井和庭院平面 / Four roof openings seen from above"></a>
  <a href="./media/atrium-3.jpg"><img src="./media/atrium-3.jpg" width="49%" alt="跨过连桥的屋顶格栅 / Roof lattice spanning two courts"></a>
</p>

从广场往上看，白色楼板在桥头展开，沿玻璃幕墙转入下一栋楼。换到正上方，可以看清四个椭圆采光井的朝向，以及连桥围出的院落。修改 `WINGS` 可调整各层轮廓，`connect` 控制连桥的位置和宽度。体量比例、景观和周边街区均为创作设定，尺寸未经测绘。

From the plaza, the white bands flare at each landing and curve around the recessed glazing. The overhead view shows how the bridges enclose courtyards between four elliptical roof openings. Edit `WINGS` to reshape the floors and `connect` to change bridge levels and widths. The proportions, landscaping and surrounding city blocks are illustrative.

<p align="center">
  <a href="./media/atrium-4.jpg"><img src="./media/atrium-4.jpg" width="74%" alt="近看树池、分枝和透光的叶簇 / Plaza planting detail"></a>
</p>

场景中 307 棵树各有独立的种子。广场近处的 14 棵树保留细枝和折面叶簇，155 棵中景树和 138 棵远景树逐级减少细节。五个机位共用同一个 GLB。换季与树形参数见[四季示例](../tree/seasons.json)，请使用当前源码构建的 Tuligo Native。

The same GLB serves all five views. Each of the 307 trees has its own seed. The plaza uses 14 detailed trees, with 155 medium and 138 distant trees elsewhere. Build Tuligo Native from this checkout for the new `tree` geometry. See the [seasonal example](../tree/seasons.json).


## 03　十二瓣青瓷 / Twelve-petal celadon

[台北故宫 · 北宋汝窑青瓷莲花式温碗](https://theme.npm.edu.tw/selection/Article.aspx?sNo=04001032) · [lotus.rs](./src/lotus.rs)

<p align="center">
  <a href="./media/lotus-0.jpg"><img src="./media/lotus-0.jpg" width="49%" alt="十二瓣青瓷主视角 / Twelve-petal celadon"></a>
  <a href="./media/lotus-1.jpg"><img src="./media/lotus-1.jpg" width="49%" alt="十二瓣青瓷第二机位 / Twelve-petal celadon, alternate view"></a>
</p>

馆藏温碗有十瓣花口。这里改成十二瓣，保留深腹和圈足，在足沿加一道细金线。内外壁共享同一组花瓣参数，俯视可以核对口沿与碗内的起伏。

The museum bowl has ten lobes. This variation has twelve, a deep body and a fine gold line around the foot. One parameter shapes both sides of the rim.

## 04　琥珀弦 / Amber Strings

[The Met · Dating Stradivari’s “Antonius” Violin](https://www.metmuseum.org/perspectives/dating-stradivari-antonius-violin) · [fiddle.rs](./src/fiddle.rs)

<p align="center">
  <a href="./media/fiddle-0.jpg"><img src="./media/fiddle-0.jpg" width="49%" alt="琥珀弦主视角 / Amber Strings"></a>
  <a href="./media/fiddle-1.jpg"><img src="./media/fiddle-1.jpg" width="49%" alt="琥珀弦第二机位 / Amber Strings, alternate view"></a>
</p>

从斯特拉迪瓦里长型小提琴的比例出发，重画琴腰和弧形面板。四根弦跨过琴桥。面板与侧板用不同深浅的程序木纹，近景能看到镶线和 f 形音孔的装饰线。

A long violin outline informed the new waist and arched soundboard. The bridge carries four strings. The f-holes are surface details, and the wood grain is procedural.

## 05　赤峰小景 / Red Peak

[The Met · Katsushika Hokusai, South Wind, Clear Sky](https://www.metmuseum.org/art/collection/search/55736) · [fuji.rs](./src/fuji.rs)

<p align="center">
  <a href="./media/fuji-0.jpg"><img src="./media/fuji-0.jpg" width="49%" alt="赤峰小景主视角 / Red Peak"></a>
  <a href="./media/fuji-1.jpg"><img src="./media/fuji-1.jpg" width="49%" alt="赤峰小景第二机位 / Red Peak, alternate view"></a>
</p>

从葛饰北斋《凯风快晴》提取红色山体和明暗色带，加入湖上鸟居、金色日轮、层云和漆黑底座。积雪与岩面共用一条起伏的边界。这个想象场景没有对应的实测地点。

The red mountain and bands of color recall Hokusai’s Red Fuji. A gate, a lake and a gold sun share a lacquered base in this imaginary landscape.

## 06　日月星盘 / Sun and Moon

[Prague City Tourism · Astronomical Clock](https://prague.eu/en/produkt/brochure-prague-astronomical-clock/) · [orrery.rs](./src/orrery.rs)

<p align="center">
  <a href="./media/orrery-0.jpg"><img src="./media/orrery-0.jpg" width="49%" alt="日月星盘主视角 / Sun and Moon"></a>
  <a href="./media/orrery-1.jpg"><img src="./media/orrery-1.jpg" width="49%" alt="日月星盘第二机位 / Sun and Moon, alternate view"></a>
</p>

把布拉格天文钟的天象表盘转成桌上摆件。偏心圆环、日月指针和十二枚珐琅色章可以分开改。指针位置为构图设定，不表示实际时间或天体位置。

The astronomical clock in Prague inspired this tabletop dial. The offset rings, pointers and twelve colored markers can be edited independently. The display does not calculate time or celestial positions.

## Reproduce

从仓库根目录运行。先生成可编辑 JSON，再用本地 [Tuligo Native](../../docs/guides/native.md) 渲染一个工程。每次使用新输出目录。下例生成小行者的 GLB、模型检查记录和两张 16 位 PNG。将 `pilgrim` 换成其他场景名即可切换模型。

Run from the repository root. Generate editable JSON with Cargo and render one project using a local Tuligo Native build with Vulkan hardware ray tracing. Use fresh output directories.

```powershell
cargo run --locked --release --manifest-path examples/six/Cargo.toml -- studies
.\dist\native\tuligo-native.exe studio studies/pilgrim.json pilgrim-take --json
```

场景名 / Scene names · `pilgrim` · `atrium` · `lotus` · `fiddle` · `fuji` · `orrery`

Waterframe 默认按每像素 192 次采样渲染本组作品，青瓷碗用 384 次，环庭的广场视角用 512 次。完整材质和布光保存在 JSON 中，单独打开 GLB 仅显示基础材质。

Waterframe rendered the plaza view at 512 samples per pixel, the celadon bowl at 384 and all other views at 192. Open the JSON projects to reproduce the procedural materials and lighting. Standalone GLBs carry base materials.
