# 从 OSM 和 DEM 生成三维街区

`tuligo-native geo` 在本机 CPU 上运行。输入是一个 JSON 方案和两份本地数据。每次只接受一种输出格式，使用新文件或新目录。

```powershell
# 默认只导出独立 GLB
tuligo-native geo plan.json district.glb --json

# 如果使用 Cesium，改用这一条。GLB 瓦片是瓦片集的组成部分
tuligo-native geo plan.json district-tiles --format 3dtiles --json

# 修改 OSM 或 DEM 后，读取上一版并生成新目录
tuligo-native geo plan.json district-v2 --format cesium --previous district-tiles --json
```

`cesium` 是 `3dtiles` 的别名。命令不会上传内容，也不会依赖 Cesium ion。用 HTTP 服务提供瓦片目录，在支持 3D Tiles 1.1 的 CesiumJS 中加载。

```js
const city = await Cesium.Cesium3DTileset.fromUrl("district-tiles/tileset.json");
viewer.scene.primitives.add(city);
await viewer.zoomTo(city);
```

## 原生街景出图

`city` 从本地 OSM、DEM 和可选的立面图集生成一个自带材质的 `city.glb`，再用本机 Vulkan 光追生成 `render/frames/000000.png`。需要支持光线追踪的 GPU。出图过程独立运行，无需 Python、Blender 或 Cesium。只需要模型或 Cesium 瓦片时使用上面的 `geo` 命令。

在仓库根目录运行。示例使用已准备的曼哈顿数据文件 `outputs/geo-midtown/map.json`、`midtown.asc` 和 `experiments/midtown_kit` 三张 JPG。数据文件未随可执行程序分发。

```powershell
$engine = ".\dist\native\tuligo-native.exe"
& $engine city experiments/native_city.json outputs/midtown-day --json
& $engine city experiments/native_city.json outputs/midtown-late --previous outputs/midtown-day --look late --json
```

项目中的 `geo` 是下文的建模方案，路径相对于项目文件。默认使用 `facade: midtown`。需要 `bounds`，细节默认以相机水平位置为中心，半径 60 米，最多 8 行，模式为 `auto`。可在 `geo.facade_detail` 中指定中心、半径、窗型及门型。相机只写在顶层 `shot`，由引擎生成细节分级所需的 `view`。坐标使用米制局部东、北、上，原点在数据范围中心。

```json
{
  "geo": {
    "osm": "map.json", "dem": "midtown.asc",
    "bounds": [-73.9836, 40.759, -73.9676, 40.7706],
    "vertical_offset_m": -31.704,
    "terrain_step_m": 10,
    "facade_library": "midtown_kit",
    "facade_detail": {"center": [-73.9756, 40.7653]}
  },
  "shot": {"eye_m": [-8, 69, 22], "target_m": [2.9, 49.6, 24.7], "lens_mm": 34},
  "look": "day", "width": 960, "height": 600, "spp": 32
}
```

- `facade_library` 可省略，省略后使用程序材质。当前只支持 Midtown 图集布局，目录需包含 1254 × 1254 的 `masonry.jpg`、`towers.jpg`、`lobby.jpg`。引擎将其分成七组可复用的基础色与粗糙度、金属度贴图。图集用于可见窗洞内侧及整片远景墙面。用 `geo --format 3dtiles` 时，叶瓦片引用同目录的共享纹理。发给他人时请保留整个瓦片目录。
- `look` 可选 `day` 或 `late`，命令行 `--look` 覆盖文件里的预设。显式 `shot.azimuth_deg`、`shot.elevation_deg` 和顶层 `art` 中的字段优先于预设。可按需指定 `--width`、`--height`、`--spp` 或 `--exr`。
- `--previous` 指向旧的 city 输出目录。引擎核对建模方案、输入文件内容和缓存 GLB 的摘要。命中时复用模型并在新目录保留一份独立 GLB。修改光线和采样不会触发重新建模。自动分级时更换镜头、分辨率、地图或图集将重新生成模型。查看 `city.json` 的 `reused`、`model_s` 和 `render_s`。
- 布局和室内来自生成素材，玻璃为有反射的非透明面，靠近窗户不会看到有视差的真实房间。当前几何细节在建模时按机位选择，移动摄影应按需求重建或选固定分级。

### 可选的街道材质

在 `city` 的 `geo` 内或独立的 `geo` 计划里指定 `"street_materials":"../src/tuligo/assets"`。路径相对计划文件，指向含 `clean_asphalt.jpg` 和 `concrete_wall_004.jpg` 两张 1024 × 1024 JPEG 的目录。仓库中的样本来源和许可见 `src/tuligo/assets/catalog.json`。缺省时保持旧模型的外观。

```powershell
& $engine city experiments/native_street_materials.json outputs/midtown-street --json
& $engine city experiments/native_street_materials.json outputs/midtown-street-late --previous outputs/midtown-street --look late --json
```

- 路面和步道使用共享底色、粗糙度和切线空间法线。法线和粗糙度由明暗变化估算。沥青每 5.2 米平铺，混凝土分缝间距 1.5 米。按非步行道路长度估计主方向，垂直街道视为同一组。无明显方向时沿东西、南北轴铺设。广场地面和步道共享坐标。为缩小近景悬空缝隙，地表覆盖层偏移缩至原来的十分之一，保留道路平滑计算。
- 同时使用 `facade_library` 时，七组模块图集会按窗格区分玻璃、金属与墙面。不同窗格使用不同的粗糙度和微小法线变化，近处的窗帘按窗洞位置选择，保持门厅图案。玻璃保留不透明的室内图案和镜面反射。立面、室内和路面细节均为推断，无法还原特定楼层的真实室内。
- `city` 把贴图嵌入一个 GLB。单独选择 `geo --format 3dtiles` 时，叶瓦片共用贴图文件。指定 `tree_sun_enu` 会优先保留占用同一套地面 UV 的预烘焙树影，地面细节和偏移调整随之关闭，立面增强仍可用。原生光追的动态阴影不需要该字段。
- 可用 `python experiments/native_street_materials.py 输出目录` 复测。脚本用相同相机、光照和引擎对比开启前后，预热后交替计时三轮，保留低机位 GLB、三组 PNG 和计时结果。换灯光时会验证模型缓存，替换任一材质样本后重新建模。

## 输入示例

```json
{
  "osm": "map.json",
  "dem": "midtown.asc",
  "bounds": [-73.9836, 40.759, -73.9676, 40.7706],
  "vertical_offset_m": -31.704,
  "dem_credit": "USGS 3DEP 1/3 arc-second n41w074, NAVD88; NOAA GEOID18 center offset",
  "terrain_step_m": 10,
  "tile_size_m": 380
}
```

* 文件相对于方案所在目录解析。OSM 支持 API 0.6 map JSON，或含节点的 Overpass JSON、含完整 `geometry` 的 way。保留关系及成员。PBF、XML、GeoTIFF 需要预先转换。程序不自动联网获取地图。
* `bounds` 顺序为西、南、东、北，单位为十进制度。省略时读取 OSM 顶层的 `bounds`。范围限南北纬 85° 内，不跨日期变更线，长宽均为 1 米至 100 公里。这是输入限制，大范围性能还需按当地数据密度实测。
* `dem` 使用经纬度、米高程的 ESRI ASCII Grid。头部需给出 ncols、nrows、xllcorner、yllcorner、cellsize，支持 xllcenter 和 yllcenter。第一行对应北侧。先补齐 NoData，覆盖完整范围。默认地形步长 12 米，范围 1–500 米。瓦片默认边长上限 400 米，范围 50–10000 米。调整后每块每边最多 256 个地形格，单 GLB 最多 700 个格。
* 传入 WGS84 椭球高时 `vertical_offset_m` 用默认值 0。其他高程基准要先换算或指定当地的加法偏移。示例取自 [NOAA GEOID18 中心点](https://geodesy.noaa.gov/api/geoid/ght?lat=40.7648&lon=-73.9756&model=14)，只适合该样区。高精度场景应逐像元换算高程。负椭球高地区用默认零高地球可能遮住地形，请用基准一致的地形或像示例一样关闭 globe。
* 按 [OSM 许可](https://www.openstreetmap.org/copyright) 展示署名并遵守 ODbL，另保留 DEM 来源。程序把来源写入 GLB 和瓦片集元数据，展示端仍需显示署名。

## 模型和分块

可选的 `"facade": "midtown"` 在近景启用曼哈顿街区的建筑和道路规则，默认 `"procedural"` 保留原有外观。两种风格都支持单 GLB 或 3D Tiles，不联网，也不调用推理模型。修改该选项时可用 `--previous` 复用未变化的远景瓦片。

* 优先使用 OSM 的 building:material、building:levels、building、start_date 和 roof:shape 等信息。按材质及建筑类型生成石材、预制框架、砂岩、砖墙、玻璃幕墙、金属竖梃和沿街玻璃。窗格、百叶、首层和色调由规则推定。
* 部分平屋顶上会放置示意设备，设备可能高出主体屋面约 1.3 米。主屋顶三角形仍保存在 Roof 批次。用于高度统计时请读取主体屋面，不要以设备最高点代替建筑高度。
* 对标出 lanes 的多车道路段绘制分道线，按 footway=crossing 和 crossing:markings=zebra 或 ladder 绘制过街条纹。位置、宽度与间距仅供可视化，不代表交通设计或实测。两种模式均未读取街景，增强版不会自动校正底图缺漏。

* 先处理建筑轮廓、分部和多多边形内环。优先使用 height，其次用 building:levels × 3.2 米，再按建筑类型估值。报告中的 building_solids 包含分部，不能直接当成楼栋数。跨整个选区外边界的建筑和失去支撑的边缘构件可能省略，建议给关注区留缓冲。建筑按中心点归属内部瓦片，包围盒覆盖完整几何。
* 绘制地形、道路、步道、水域、绿地和 OSM 单株树木。道路按宽度、车道数或类型估宽。水面和道路跟随地形，未建模桥梁净空、隧道和水文高程。墙色简化，近景窗格是程序纹理，屋顶为平面。未使用街景、实测立面和卫星贴图。
* 顶点使用 WGS84 地心坐标转局部东、北、天坐标，GLB 使用米制 Y 向上，Z 指向南。单文件的 extras.enu_to_ecef 与 3D Tiles 根节点 transform 记录定位。叶节点 extras.buildings 记录 OSM 编号、是否分部、高度依据和 Roof 批次内从零开始的三角形区间。
* 3D Tiles 1.1 使用四叉树、REPLACE 和 GLB 内容。父级降低地形分辨率，按距离省略窗格、小建筑、窄路和步道。默认几何树只在叶节点出现。几何误差是显示调度估值。单块内按材质合批。大范围仍需把输入读入内存。
* `--previous` 仅用于自己可信的上一次导出。根据各块要素、地形样本、坐标参数和版本识别变化，校验内容后复制未变瓦片，损坏或缺失的文件会重建。仍要读取原始输入和写出完整新目录。报告分别记录 load_s、build_write_s、elapsed_s、built 和 reused。

## 可选树木细节

在计划中加入 `"trees": "canopy"`，保留原来的 OSM 单株坐标和高度规则。省略该项或指定 `"simple"` 时保持原来的几何树。树形、朝向、冠幅为确定性推断，未按街景或树种调查校正。

* 3D Tiles 按瓦片的细节层级切换。叶层使用简化立体树干和 8 张分层枝叶面片，上一级使用 3 张投影面片，更远层使用 2 张。只有一层的瓦片集只使用近景。每块按原型批量提交位置、旋转和缩放，要求查看器支持 [EXT_mesh_gpu_instancing](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Vendor/EXT_mesh_gpu_instancing)。每个原型在每个细节层级共用一个 PNG，请连同 tileset.json 和 GLB 一起部署。统计中的 triangles 和 leaf_triangles 按实际实例展开计数。
* 近景的主干和分叉保留完整的立体结构，沿网格边减面，平滑后按三角形夹角加权计算法线。每棵原型的树干有 900 个三角面，自动检查是否有开口和脱离主体的碎片。树皮取自原始材质图中连续的树皮区域，按树干局部坐标重复映射。近看斜枝时纹理会有拉伸。树冠采用双面透明裁剪和预烘焙光照，贴近树枝观察可能看出面片。
* 使用 `"trees": "canopy"` 时，可加 `"tree_sun_enu": [0.48, 0.64, 1.3]` 为近景烘焙树影。三个分量按东、北、天排列，从地面指向太阳，与示例查看器的入射方向相反。向上分量须为正，水平长度最多是向上分量的五倍。省略该项即可关闭烘焙。树干和枝叶沿光线投到地形、水面、道路和步道上，按实际树位、旋转和缩放计算，跨瓦片树木也计入缓存依赖。改变太阳方向需要重新导出。建筑立面和其他树木不接收这种阴影，启用实时树影时请关闭烘焙，以免影子叠加。
* 单 GLB 只保存近景，用普通节点复用网格并内嵌纹理。两种导出方式每次只写指定的格式。建议用支持 glTF 贴图和透明裁剪的查看器。
* 原型来自项目已有的 Poly Haven [Island Tree 01](https://polyhaven.com/a/island_tree_01) 和 [Island Tree 02](https://polyhaven.com/a/island_tree_02)。预处理结果位于 `src/tuligo/engine/runtime/src/native/geo/trees`，已编入程序，导出时无需加载原始高模。调整布局、贴图或树干时，先在仓库根目录运行下列命令，再重编程序并更新缓存版本。

```powershell
cargo run --release --example bake_canopy --manifest-path src/tuligo/engine/runtime/Cargo.toml --target-dir build/native --locked --offline
```

## 道路纵坡、横坡与地形衔接

生成 GLB 或 3D Tiles 时，默认使用 `"road_profile": "smooth"` 按路网调整高程。要复现旧版贴地效果，请显式设置 `"road_profile": "drape"`。两种方式均保留原始 DEM。切换模式会使原有瓦片缓存失效。

* 按最长 5 米的间隔采样机动车道中心线。使用 42 米半径内的中心线采样平滑纵断面，同时保留一半原采样权重。生成网格时沿切线方向对前后 32 米内的断面加权，在路口优先采用更近的中心线。
* 横断面使用浅抛物线路拱，目标边缘横坡为 1.5%。路外先留出最多 6 米衔接带，再用约 22 米过渡回原高程。标线、路边步道、树根与树影共用同一地形网格。各级瓦片共用同一套断面数据。
* 仅地面机动车道参与拟合，跳过步道、服务道路、机耕道及带桥梁或非零层级标记的路段。相邻道路可能相互影响。网格较粗时横坡会被插值削弱，局部纵坡也可能因路口衔接而增大。此模式供可视化使用，不提供测量级道路高程或分层桥梁几何。

## 曼哈顿中城试验

示例范围约 1.74 km²。使用 [OSM 地图切片](https://api.openstreetmap.org/api/0.6/map.json?bbox=-73.9836,40.759,-73.9676,40.7706)、[USGS 3DEP](https://data.usgs.gov/datacatalog/data/USGS%3A3a81321b-c153-416f-98b7-cc8e5f0e17c3) 的 [n41w074 1/3 角秒高程栅格](https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/13/TIFF/current/n41w074/USGS_13_n41w074.tif)。从栅格截取西南角约 (-73.985, 40.75704) 的 216 × 162 个样本，NAD83 与 WGS84 水平基准在本次街区示意中近似处理。使用 [纽约市建筑数据](https://data.cityofnewyork.us/City-Government/Building-Footprints/5zhs-2jue/about_data) 的 within_box(the_geom,40.7706,-73.9836,40.759,-73.9676) 查询结果作对照。按[元数据说明](https://github.com/CityOfNewYork/nyc-geo-metadata/blob/master/Metadata/Metadata_BuildingFootprints.md)将有效屋顶高度从英尺换算为米。

本地试验目录为 outputs/geo-midtown，原始公开数据和生成物不随源码分发。保留该目录时，可在仓库根目录运行以下分析。分析脚本使用 Python、NumPy、Shapely、pyproj 和 psutil，建模本身只需原生程序。

```powershell
python experiments/geo_midtown.py outputs/geo-midtown outputs/geo-midtown/tuligo-native.exe --runs 5
```

脚本用已保存的 map.json、midtown.asc、plan.json、nyc.json、Manhattan.glb 和 cesium 目录，独立导出两种格式。增量测试只在临时副本中把 way 463593207 的高度提高 5 米。每项计时包含启动、解析、建模和本地写盘，不含网络和数据预处理。按唯一 BIN 对照完整非分部建筑，从 GLB 屋顶三角形还原坐标，在 UTM 18N 计算轮廓交并比与质心距离。[纽约 OSM 曾导入市政数据](https://wiki.openstreetmap.org/wiki/New_York_City)，此项仅检验数据一致性。

### 可选的曼哈顿日景预览

本地样区保留了 `midtown-shade.json`、`map.json`、`shade` 瓦片和 CesiumJS 预览程序。运行下列命令可重建街道物件和建筑投影所需的三角形数据，然后打开日景。

```powershell
python experiments/geo_look.py
python outputs/geo-midtown/view.py --look
```

查看器中的“切回原版”和“查看日景”会保留所选预设机位。日景从项目内的 Poly Haven 资源加载天空、草地、沥青、铺装和混凝土。玻璃近似反射天空，建筑阴影采用固定日照方向。汽车、路灯按路网规则推定，未使用街景照片。预处理只适用于这个样区的二级叶瓦片、局部坐标、三角网布局和材质约定。它独立于导出命令，原始瓦片和单格式导出行为不变。

在本地使用 Python Playwright 和 Chromium 执行 `python outputs/geo-midtown/check_day.py` 可重新截取六个机位，并在 1440 × 900 下分别跑三轮。打开 `outputs/geo-midtown/day-compare.html` 拖动分隔线查看前后效果。计时结果在同目录的 `day-browser.json` 中，加载时间从访问本地页面算到初始视图瓦片加载完成、日景后处理就绪。帧率按每条路线预热 35 帧之后的 120 个渲染间隔计算。

### 中央公园南街实拍立面试验

用 `outputs/geo-midtown/Open-Fronts.cmd` 打开三维漫游，或直接在浏览器打开同目录的 `fronts-compare.html`。两版使用相同的平滑道路瓦片和日景。为便于切换，实拍辅助版本另载入一个以样区 ENU 坐标为基准的立面图层，视距超过 1,300 米后隐藏。运行时不联网取图，不改变单格式导出设置。

在仓库根目录运行 `python experiments/geo_fronts.py` 会读取样区中的 `midtown-default.json`、`map.json`、`roads` 叶瓦片以及 `photo-data` 中三张照片和来源记录，重新生成 `cps-fronts.glb`。本地预览使用 `python outputs/geo-midtown/view.py --fronts`，六机位截图和三轮计时使用 `python outputs/geo-midtown/check_fronts.py`。详细结果在 `fronts-browser.json`。

摄影均为 Ajay Suresh，经 Wikimedia Commons 获取。使用[50 号入口](https://commons.wikimedia.org/wiki/File:The_Ritz-Carlton_New_York,_Central_Park_(Hotel_St._Moritz)_(51396627460).jpg)和[36 号入口](https://commons.wikimedia.org/wiki/File:Park_Lane_Hotel_(48063998571).jpg)两张 [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/) 照片以及[50 号街角](https://commons.wikimedia.org/wiki/File:The_Ritz-Carlton_New_York,_Central_Park_-_2026_(55283844589).jpg)的 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 照片。图层包含来源和许可元数据。使用时请保留署名、链接和变更说明。

本次手动指定照片控制点和对应 OSM 墙边，程序据此生成投影纹理、分层窗格和门头。高层重复延展，30 号和 40 号仅按 36 号照片中相邻墙面局部推算，遮挡处和阳台为补建。不能把图层生成耗时当成从原始街景到整街自动重建的耗时。

### 曼哈顿 AI 立面图集试验

在 `outputs/geo-midtown` 里打开 `kit-compare.html`，可拖动分界线或按空格比较九个机位。运行 `Open-Kit.cmd` 可在本地三维场景中切换预设机位和立面版本。两版共用道路、建筑形体、树木、日景光照和相机。门牌号只用于定位，AI 推断的外观不能作为实景记录。

三张原图、内置 imagegen 的最终提示词和分发用 JPEG 在 `experiments/midtown_kit`。各图含四种样式。手动核对图集中的开间数、层数和像素边界后，`midtown_kit.js` 按单窗采样，固定窗帘和室内变化，宽门面在一个入口两侧延展橱窗。更换原图时也要重新校准采样区域。玻璃沿用日景反射近似，图集只提供外观颜色，窗框和室内没有独立几何。

从仓库根目录运行以下命令。需要现有 `roads` 平滑瓦片和日景资源。只有从 PNG 重新编码 JPEG 时才需要在 Windows 上先运行 `./experiments/midtown_kit/encode.ps1`。

```powershell
python experiments/geo_kit.py
python outputs/geo-midtown/view.py --kit
python outputs/geo-midtown/check_fronts.py --kit
```

处理脚本只更新二级叶瓦片中七类原立面的 UV 坐标。U 的每 64 个单位区分一种样式，首层单独按门面宽度排布。三张 JPEG 由查看器着色器共享。通用 3D Tiles 查看器会使用内嵌的程序化材质，首层排布会有差异。远景保留原有简模。这个选项独立于默认导出，不会同时导出其他格式。

`kit-build.json` 记录从本地已有瓦片到试验包的耗时和大小，包含复制和写盘，不含生图、人工校准和原始建模。`kit-browser.json` 记录本地加载和两条路线各三次测量，使用 1440 × 900 的新页面，先预热 35 帧，再统计 120 个渲染间隔。两版都从南街 50 号机位加载，AI 版还要等三张图集可用。

若加载波动较大，再执行 `python outputs/geo-midtown/check_fronts.py --kit --load-only`，将额外四轮加载和最耗时的资源记录在 `kit-loading.json`。合并两份结果中的原始 `runs` 可计算每个版本七次加载的中位数。

### 曼哈顿三维立面构件

在 `outputs/geo-midtown` 内打开 `modules-compare.html` 查看 12 个相同机位的实渲截图，拖动分隔线或按空格切换画面。运行 `Open-Modules.cmd` 可进入同一个样区漫游。对照组使用上一版 AI 图集，两组采用相同的建筑、道路、日景和三张图集。地址仅标识镜头位置。

从现有的 `kit` 目录重建时，在仓库根目录执行以下命令。

```powershell
python experiments/geo_modules.py
python outputs/geo-midtown/view.py --modules
python outputs/geo-midtown/check_fronts.py --modules
```

`geo_modules.py` 按每面墙 16 个单精度数记录局部坐标、朝向、宽高、图集样式、开间与楼层、着色参数，输出 `modules.bin`。文件头含 MOD1 标识、记录数、记录长度和空间分组边长。该布局与生成它的 `kit` 一一对应。重新生成建筑或改变图集排布后需同步更新。构件由 `experiments/midtown_modules.js` 在 Cesium WebGL2 查看器中生成并实例化，通用 3D Tiles 查看器不会加载这一层。默认导出和单格式选择保持不变。

* 在 80 米内，砖楼和石材楼的墙面向外增加一层带窗洞的外墙，原墙面作为玻璃所在的背板。金属和玻璃幕墙使用竖梃与水平分格。室内使用视线与虚拟盒子的交点调整图集采样，模拟部分窗户的视差，无法入室。
* 在 300 米内，门头、雨棚、腰线和檐口单独按距离显示。近景窗格按单个开间中心计算距离，较长的横向构件按离相机最近的位置计算。过渡段会逐渐缩小构件深度。更远处沿用原场景的图集和瓦片层级。
* 原型按视野和墙面朝向筛选，在相机移动后刷新实例缓冲区。构件光照使用样区深度和局部明暗近似，没有逐件做动态投影。窗花、门洞和商铺位置都属于风格推断，原始图集的窗台与三维装饰在局部会有重叠。

`modules-build.json` 记录读取已有瓦片并写出布局的耗时及体积，不含生图、基础建模和运行时实例组装。`modules-browser.json` 包含同机位选择的瓦片、按视野提交的构件数量和三轮本地测试结果。两组以 1440 × 900 从同一机位加载，在 50 号楼前、沿街和石材立面斜侧分别移动。每条路线预热 35 帧，再计时 120 个渲染间隔。可追加 `--load-only` 选项单独做四轮页面加载。

### 将近景构件直接写进 GLB

可在已有的 `geo` 计划中加入以下两个字段。这里以中城街景镜头为例。

```json
{
  "facade": "midtown",
  "facade_detail": {"center": [-73.9756, 40.76530], "radius_m": 60, "rows": 8}
}
```

`center` 是范围内的经纬度。只选距中心不超过 `radius_m`（1–500 米）的外墙段，选中后按整段生成。开间与楼层沿用贴图的排布，`rows` 限制自下而上的窗格行数（默认 6，允许 1–40）。根据立面样式增加窗台、线脚、竖梃或雨棚。构件几何随模型进入光追，可产生遮挡和投影。位置和样式由程序推断，贴墙面允许开口，不应用作测绘或实体加工依据。

仅单个 GLB 或最细层瓦片写入构件，省略 `facade_detail` 保持原有输出。用 GLB 的 `extras.inferred_trim_pieces` 查看构件数。每瓦片最多 80,000 件，超限时缩小半径或减少行数。该范围在导出时确定，镜头移动不会动态改变。无需另载 Cesium 实例脚本。

### 门窗洞口与自动细节分级

中城街景可以用同一组参数控制立面构件与观察范围。将以下字段并入原计划。

```json
{
  "facade": "midtown",
  "facade_detail": {
    "center": [-73.9756, 40.76530],
    "radius_m": 60,
    "rows": 8,
    "mode": "auto",
    "window": "auto",
    "door": "double",
    "infill": "glazed",
    "recess_m": 0.22,
    "view": {
      "eye_m": [-8, 69, 22], "target_m": [2.9, 49.6, 24.7],
      "lens_mm": 34, "sensor_mm": 36, "width": 960, "height": 600
    }
  }
}
```

| 模式 | 使用场景 | 导出行为 |
| --- | --- | --- |
| `trim`（省略模式时默认） | 兼容旧计划 | 保留整面贴图，添加凸出的装饰件。只使用中心、半径和行数。 |
| `openings` | 多机位共用模型或复核洞口 | 对选中的合适开间全部开洞并制作精细构件。去掉 `view` 字段。 |
| `auto` | 单张透视图 | 使用 `view` 的机位和分辨率，在生成几何前逐开间分级。 |

**构件选择**　`window` 可取 `casement` 十字分格窗、`sash` 上下分格窗、`picture` 整面窗或 `curtain` 幕墙。默认 `auto` 依据立面类型选型。带首层商业橱窗的外墙在中间开间尝试布置 `double` 双扇门或 `single` 单扇门，`none` 仅保留橱窗。按门宽采样地形确定门槛。层高、开间宽度或净高不足时会跳过对应构件。门的位置、数量和样式由程序推断，未核实实际出入口。

**洞口**　墙面在洞口四周分片，内侧单独生成回折面。`recess_m` 为外墙至填充面距离，允许 0.06–0.60 米。`glazed` 放置有色不透明 PBR 面板，用于外观渲染，未模拟室内透射。`open` 去掉面板、门扇和跨洞分格，保留周边框与窗台。核对整片范围的空洞请用 `openings` 加 `open`。这仍是外壳模型，不包含室内楼板、房间或可加工的封闭实体。

**分级**　视点和目标点与 Tuligo 透视镜头共用本地东、北、天坐标，单位为米。水平焦距像素数等于画宽乘镜头焦距再除以传感器宽度。将开间宽高的较短边乘以焦距像素数，除以视距，再乘以朝向余弦的平方根，得到估计像素大小。达到 24 像素使用精细构件，达到 9 像素且不足 24 像素时保留洞口并简化线脚和分格。更小、背向或超出画面保护范围的开间复用原贴图。判定只针对所选行和墙段，未做遮挡剔除。机位改变时须重导出，可用 `--previous` 复用范围外的瓦片。长镜头或多机位共用时建议固定使用 `openings`。

GLB 的 `extras.facade_openings` 以及各建筑的同名字段记录 `full`、`shell`、`atlas` 候选开间数和已开出的 `windows`、`doors` 数量。每瓦片最多 16,000 个真实洞口、80,000 个装饰构件。超限时缩小范围或行数。

### 道路对照

两组日景共用 OSM、DEM、太阳方向和镜头。样区目录内保留了 `shade` 贴地瓦片和 `roads` 平滑瓦片。使用 `Open-Roads.cmd` 交互漫游，或直接打开 `roads-compare.html` 对照同机位截图。以下命令用于从仓库根目录重新检查现有样区。

```powershell
python experiments/geo_look.py --measure
python experiments/geo_look.py --roads --measure
python outputs/geo-midtown/road_runs.py
python outputs/geo-midtown/check_roads.py
```

`road_runs.py` 用同一可执行文件交替完成两组各六轮新目录导出，计时包括进程启动和写盘，不含网络、额外的车辆与路灯模型和浏览器。重新生成平滑版街道物件及遮挡数据可运行 `python experiments/geo_look.py --roads`。纵向起伏按每个采样点与前后各 10 米高程均值的绝对差计算。中央公园南侧采用 OSM way 5670253 的约 222 米直线段，每米取样，左右测点各距中心 9 米。另取样区内至少 50 米、完整落在区内且能连续采样的主次道路、三级道路和居住街道直线段，每 5 米取样，两侧各距中心 2.5 米。
