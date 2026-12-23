# 红线卫星图与景观彩平

`tuligo landscape` 在本地按原图方向绘制二维公园概念方案。安装包的可选依赖为 `tuligo[landscape]`，开发仓库可用 `python -m pip install -e ".[landscape]"`。已具备兼容的 OpenCV、Shapely 2.1 及以上版本时可直接使用。无需 GPU 或联网。

## 从单张底图开始

```sh
tuligo landscape site.jpg run01 --json
tuligo landscape site.jpg run02 --plan run01/plan.json --seed 73 --json
```

选择完整、连续的鲜红色闭合线，避开其他红框。拼图可用 `--crop X Y W H` 选取底图。四个值分别是左上角横坐标、纵坐标、宽和高。裁幅中出现多块明显闭合区域或红线缺口时会提示重新检查。默认输出 1792 × 1200，可指定 `--width` 和 `--height` 等比适配画布，余量留白。每次使用新目录。

没有提供园路控制点时，程序根据地块内缩范围、长轴和可用空间生成环路、草坪、广场与入口。狭小地块可能仅有一条环路。自动入口只依据形状推定，需人工核对道路、河岸、通行及保留要素。程序未识别建筑用途、水系、古树或地下设施。特别狭窄或复杂的场地建议给定走线。

## 滨河社区公园案例

[原帖](https://xhslink.com/o/8xDalzlnUWJ)第一张上下对比图尺寸为 1080 × 1440。以原尺寸本地文件 source.jpg 测试。下半幅只供目视参考。下列两条命令仅读取上半幅的同一窗口作图。

```sh
tuligo landscape source.jpg automatic --crop 182 27 806 540 --json
tuligo landscape source.jpg guided --plan examples/landscape/river-park.json --json
```

第二条命令使用按参考图布置的曲线控制点、节点、部分树位和文字。河道、道路和屋顶是根据底图绘制的背景示意。其余配植、材质、阴影和人物由程序生成。该示例的坐标只适用于上述原图。

## 设计与三维试验

独立的滨河步行方案在临路侧布置两个入口，设置邻里庭院、林间花园和两处滨河平台。下方比例仅用于测试，底图无实测比例尺。

```sh
tuligo landscape source.jpg river-walk --plan examples/landscape/river-walk.json --concept-scale 0.32 --json
tuligo preview river-walk/study.glb top.png --azimuth -90 --elevation 90 --width 1792 --height 1200 --samples 2
tuligo preview river-walk/study.glb angle.png --azimuth -73 --elevation 49 --width 1536 --height 1040 --samples 2
tuligo validate river-walk/study.glb --ground -1 --json
```

彩平由二维图层绘制。提供 `--concept-scale` 或方案中的 `concept_scale` 后，同一份面域和树位还会生成三维试验模型 `study.glb`。每个像素的假定米数仅用于模型换算，原点为地块形心，地面标高取零。树高、屋顶体量、水面标高和地块厚度均为示意。修改方案后换目录重建。直接修改 GLB 不会更新二维图。只有 `preview` 生成的两张图直接取自三维模型。

三维乔木的树干、侧枝、细枝和折面叶簇均为网格。每株树独立分件，按树位和设定冠幅生成，朝向、疏密和色调由种子控制。二维树冠和三维树冠共用配色范围，单株外缘和颜色会有差异。叶簇用于园区尺度表现，不能用于单叶特写或推算真实树种、冠层透射率。大量配植时请预留渲染临时空间。

- `checkpoints` 是命名坐标字典。设置后先核对座椅占地，再从铺装扣除座椅，将剩余面向内收缩 `clear_width_px` 的一半，核对各点是否还处于同一连通区域。该检查不涉及坡度或实际交通组织。
- `water_views` 每项是 `[从零开始的座椅编号, 目标 x, 目标 y]`。有模型时从座椅中心上方、离地 1.15 米处向示意水面发射单条射线。看 `report.json` 的 `model.readback`，逐项检查第一个相交物、地表面积差和树干位置误差。出图成功不能替代视线检查或模型验收。

## 从三维模型直接渲染水彩

已有 `study.glb` 时，只需运行 `preview`。下列两张俯视图使用相同的机位、光照和构图。第三张切到斜视，便于核对树冠、树干和投影。

```sh
tuligo preview river-walk/study.glb studio.png --width 1792 --height 1200 --samples 2 --azimuth -90 --elevation 90 --light 135 --frame-fill 1
tuligo preview river-walk/study.glb watercolor.png --width 1792 --height 1200 --samples 2 --azimuth -90 --elevation 90 --light 135 --frame-fill 1 --style watercolor --site-outline
tuligo preview river-walk/study.glb oblique.png --width 1536 --height 1040 --samples 2 --azimuth -73 --elevation 49 --light -145 --style watercolor
```

渲染器直接读取网格和材质，计算可见面与投影，再加入纸纹、晕染和轮廓。景观材质按名称配色，叶簇保留模型中的色差。其他材质按原色做水彩处理。铺装缝和水纹是着色效果。渲染不读取卫星图、二维彩平或方案文件，也不会补画模型里没有的人物和标注。

`--frame-fill` 控制正交取景填充率，默认 0.87，设为 1 可贴近画幅边缘。`--site-outline` 仅用于垂直俯视的水彩模式，单独投影 Lawn、Grove、Planting、Walk 和 Deck 地表并对轮廓做显示平滑。红线仅示意模型范围，无法代替实测用地边界。去掉此选项即可生成无红线版本。添加 `--json` 可核对输入模型的 SHA-256 和渲染参数。

## 河岸灌木与活动人物

`examples/landscape/river-walk.json` 已包含两岸灌木和五类人物。生成三维模型时使用这些设置。二维图层仍按原有规则绘制，核对新增构件请用 `preview` 渲染 `study.glb`。

- `bank_shrubs` 设为 `true` 后，沿 `context.water` 的原始岸线在岸上生成多枝灌木，避让道路、建筑占地和指定的看水视线。每丛按 `Shrub_000` 等名称独立建模。图中红线以外的配植是环境示意。
- `visitors` 按活动分组。`walk`、`jog`、`talk`、`stretch` 分别表示散步、慢跑、交谈和伸展，每项为 `[x, y, 朝向角度]`，从底图向右开始顺时针计角。`sit` 每项为 `[座椅编号, 沿座椅长轴偏移米数, 朝向侧]`，编号从 0 开始，朝向侧取 1 或 -1，分别对应座椅长轴方向顺时针或逆时针转 90°。人物是独立的静态网格。检查脚底支撑面和座椅位置，未模拟人流或动作过程。

用 `--detail X Y ZOOM` 在原始构图上指定局部中心和放大倍数。X、Y 从画面左上角起算，取 0 到 1，放大后按新机位范围重新投影并计算阴影。滨河平台近景可用下列命令复现。

```sh
tuligo preview river-walk/study.glb riverside.png --width 1440 --height 860 --samples 2 --azimuth -64 --elevation 32 --light -145 --frame-fill 1 --detail 0.52954 0.5989 6.1 --style watercolor
```

## 修改方案

`plan.json` 保存布局和随机种子，可作为下一次的 `--plan`。坐标为按 EXIF 方向摆正后的完整输入图像像素，原点在左上，向右、向下为正。修改裁幅不会移动图元。长度以源图像素表示，角度为顺时针度数。

- `paths` 中每项提供 `points` 和 `width`。使用 Catmull-Rom 曲线插值。首条必须设 `closed: true`，用来划定主草坪。后续可设 `kind: "deck"` 表示木平台。门口的走线可延伸出边界再裁切。铺装面必须连通。
- `plazas`、`beds`、`clearings` 依次表示广场、种植岛、自动布树时的留空区。每项为 `[中心 x, 中心 y, 横半径, 纵半径, 角度]`。
- `trees` 指定固定树位 `[x, y, 冠幅半径]`，树心必须在红线内且避开铺装。程序随后补植。`unit` 为每绘图单位对应的源像素数，影响自动配植、线宽、字号与配景。`benches` 为 `[x, y, 角度, 长度（绘图单位）]`。
- `labels` 中每项使用 `text` 和 `at: [x,y]`，可加 `angle` 及引线折点 `leader`。缺少中文字体时用 `--font` 指定本地字体。
- `context` 可给出 `water` 轮廓、`roads` 中心线与宽度、`roofs` 多边形列表，仅供表现周边环境。

## 查看结果

`plan.png` 为带标注的总平面，`clean.png` 去掉文字与引线，保留红线。未设置标注时两张一致。`layout.svg` 保留地块、草坪、铺装、平台、种植岛和树冠的矢量图层，不含底图、文字和配景特效。

`report.json` 记录裁幅、像素面积、裁去的铺装面积、裁切后越界面积、连通性和示意树数。程序以红线内缘为裁切依据，PNG 中的细红线经过简化以便阅读。像素面积不能直接换算用地面积，铺装连通也无法证明通行净宽、无障碍或工程合规。结果仅供设计试验。
