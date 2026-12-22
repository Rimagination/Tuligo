# 资产与材质

工程材质先查 [图册](../assets/library.html) 或执行 `tuligo assets 池壁 --verify`。使用 [MaterialCraft](materialcraft.md) 连接四通道 PBR，覆盖下方相同的 GLB 材料槽。shelf 自动加载 assets/engineering/catalog.json。模型和树的资产规则仍然独立。

`tuligo assets 乔木 --limit 3 --verify` 按标签交集查找。可用 --catalog P/library/catalog.json 添加项目目录。实物尺寸与接口先核对。资产的使用权按来源记录另查，打包和公开是不同操作。

内置 Poly Haven CC0 的两株阔叶树、混凝土、草地和沥青。catalog.json 记录版本、来源、相对路径、SHA-256 和树木的依赖文件。用 Shelf.load 获取路径及检查依赖，Shelf.lock 写入资产锁，供 tuligo project 复验。工程对象使用米制，固定种子与版本，记录版本变更。新资产放项目库。键名采用 mat.name@1 或 veg.name@1。kind 可选 material、collection、texture、data，填写 file、unit、tags、use、source、license、sha256。相对目录保持不变。

```python
from tuligo.engine.shelf import Shelf
lib=Shelf()
for key in ("mat.concrete@1","mat.grass@1","mat.asphalt@1","veg.island_tree_01@1","veg.island_tree_02@1"):
    lib.load(key)
lib.lock("assets.lock.json")
```

art.json 的 aliases 将 GLB 材料名映射到内置槽。没有材料或需逐构件指定时用 node_materials 按 GLB 节点名映射。materials 可覆盖线性 color、roughness 和 metallic，带纹理槽的颜色为乘数。常用槽为 rc、stone、turf、tar、gal、steel、glass、w_blue、w_ox、w_dark 和 river。cast 调模板缝与混凝土表面，grass 为色差，grain 为法线扰动，grass_lift 提亮草面，wave 与 cross 分别控制波幅和交叉波，water 为水体颜色乘数。玻璃及水面是外观材质，不能据此宣称已模拟透射或流体。其他自定义贴图和树种需明确接入 Rust 的 scene.rs 与 garden.rs，单纯登记目录不会自动替换。

```json
{"aliases":{"C30":"rc","Grass_A":"turf"},"node_materials":{"deck":"gal","wall":"rc"},"materials":{"gal":{"metallic":0.82,"roughness":0.23}}}
```

需环境时，shot.json 的 context 指向项目内的场景 JSON。每株 trees 条目为 [x,y,地面高程,树型0或1,横向缩放基准米,纵向缩放基准米,树高米,绕Z角度]，横纵基准与高度同值时保持原型比例。shrubs 的键 0 至 4 是不同颜色的灌木，5 至 7 用于远景林带，条目为 [x,y,z,宽,深,高]。只给允许绿化的区域加树，避开道路、管线检修、设备包络和主要视线。canopy 影响背景冠幅，grove 控制颜色离散，leaf_spray 控制灌木细节。场景装饰不得进入工程量或改变核验 GLB。

```json
{"trees":[[2,6,0,0,4,4,5.8,15]],"shrubs":{"0":[[2,5,0,0.9,0.8,0.55]]}}
```

可选的 meshes 仅用于自备背景。每项给出 kind、file、n、mat，二进制文件开头为 n 个小端 float32 XYZ 顶点，其后为小端 uint32 三角形索引，Z 向上。mat 包含 rgb、r、m，依次为线性三色、粗糙度、金属度。河流使用 river，场外地表用 land，城市为 city。
