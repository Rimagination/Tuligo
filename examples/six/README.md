# 六种建模题材与材质 / Six studies in form and material

[从经典形象出发 / Six variations on familiar forms](./classics.md)

![材质与造型 / Form and material](./cover.jpg)

每组用同一模型拍两个角度。点击图片查看 1600 × 1200 大图。每个场景都有独立的 Rust 源文件，[材质配置](./src/finishes.rs)集中控制纹理、表面粗糙度与光学效果。

Each pair shows one model from two cameras. Open the image for the full render or the Rust source to change its shape. [Finish settings](./src/finishes.rs) control textures, roughness and optical effects.

[材质对照 / Materials](#materials) · [生成工程与渲染 / Reproduce](#reproduce)

### 角色造型 · 小熊猫 / Character design · Red panda

[panda.rs](./src/panda.rs)

<p align="center">
  <a href="./media/panda-0.jpg"><img src="./media/panda-0.jpg" width="49%" alt="小熊猫，主视角 / Red panda, main view"></a>
  <a href="./media/panda-1.jpg"><img src="./media/panda-1.jpg" width="49%" alt="小熊猫，第二机位 / Red panda, alternate view"></a>
</p>

看面颊和围巾交织的纱线，再对照眼睛上的高光。修改 `tail` 曲线，尾巴的九段色带会一起移动。

Compare the woven cheeks and scarf with the glossy eyes. Edit the tail curve to move all nine bands.

### 机械拆解 · 表盘与机芯 / Exploded view · Timepiece

[watch.rs](./src/watch.rs)

<p align="center">
  <a href="./media/watch-0.jpg"><img src="./media/watch-0.jpg" width="49%" alt="表盘与机芯，主视角 / Timepiece, main view"></a>
  <a href="./media/watch-1.jpg"><img src="./media/watch-1.jpg" width="49%" alt="表盘与机芯，第二机位 / Timepiece, alternate view"></a>
</p>

把齿轮、游丝和表盘分层展开。近景可以看清游丝的绕向。这是结构示意，未验证传动和装配公差。

The close-up shows the spiral between the dial and gears. This is an illustration. Gear engagement and tolerances are unverified.

### 建筑空间 · 泳池住宅 / Architecture · Pool house

[villa.rs](./src/villa.rs)

<p align="center">
  <a href="./media/villa-0.jpg"><img src="./media/villa-0.jpg" width="49%" alt="泳池住宅，主视角 / Pool house, main view"></a>
  <a href="./media/villa-1.jpg"><img src="./media/villa-1.jpg" width="49%" alt="泳池住宅，第二机位 / Pool house, alternate view"></a>
</p>

木格栅、颗粒墙面、镀膜玻璃和泳池在同一场景里。降低机位后，水波把立面的倒影拉成细线。

A lower camera brings the timber screens and pool reflections into view.

### 乐器 · 原声吉他 / Instrument · Acoustic guitar

[guitar.rs](./src/guitar.rs)

<p align="center">
  <a href="./media/guitar-0.jpg"><img src="./media/guitar-0.jpg" width="49%" alt="原声吉他，主视角 / Acoustic guitar, main view"></a>
  <a href="./media/guitar-1.jpg"><img src="./media/guitar-1.jpg" width="49%" alt="原声吉他，第二机位 / Acoustic guitar, alternate view"></a>
</p>

看斜光下的面板木纹、深色侧板与六根琴弦。两种木纹沿用相同的程序纹理，分别调整底色、尺度和粗糙度。

The soundboard and sides share a wood generator with different colors, scales and roughness.

### 地形景观 · 雪山河谷 / Terrain · Alpine valley

[valley.rs](./src/valley.rs)

<p align="center">
  <a href="./media/valley-0.jpg"><img src="./media/valley-0.jpg" width="49%" alt="雪山河谷，主视角 / Alpine valley, main view"></a>
  <a href="./media/valley-1.jpg"><img src="./media/valley-1.jpg" width="49%" alt="雪山河谷，第二机位 / Alpine valley, alternate view"></a>
</p>

用同一高度函数划分河岸、林带和雪线。切换俯视角看桥的位置。地形为程序生成，未使用实测高程。

The riverbanks, tree line and snow bands share a synthetic height field. The overhead view shows the crossing.

### 陶瓷工艺 · 青釉香水瓶 / Ceramics · Glazed perfume bottle

[flacon.rs](./src/flacon.rs)

<p align="center">
  <a href="./media/flacon-0.jpg"><img src="./media/flacon-0.jpg" width="49%" alt="青釉香水瓶，主视角 / Glazed perfume bottle, main view"></a>
  <a href="./media/flacon-1.jpg"><img src="./media/flacon-1.jpg" width="49%" alt="青釉香水瓶，第二机位 / Glazed perfume bottle, alternate view"></a>
</p>

瓶身的 32 道竖棱由曲面构成。青釉的高光沿棱线延伸，与瓶颈的金属环形成对照。

Thirty-two flutes shape the reflections on the glaze. Compare them with the polished metal rings on the neck.

## Materials

同一只小熊猫，固定形状、灯光、镜头和背景。上排从左到右为亚麻织物、胡桃木纹、青釉，下排为斑点陶、铜色金属、镜面银色金属。观察额头反光的宽度和尾巴上的纹理。

The model, lighting, camera and background are fixed. The top row shows linen, walnut and celadon glaze. The bottom row shows speckled stoneware, copper and polished silver finishes.

![六种材质对照 / Six finishes on the same model](./materials.jpg)

## 扩展案例 / More examples

### 交通工具 · 双翼飞机 / Vehicles · Biplane

[plane.rs](./src/plane.rs)

<p align="center">
  <a href="./media/plane-0.jpg"><img src="./media/plane-0.jpg" width="49%" alt="双翼飞机，主视角 / Biplane, main view"></a>
  <a href="./media/plane-1.jpg"><img src="./media/plane-1.jpg" width="49%" alt="双翼飞机，第二机位 / Biplane, alternate view"></a>
</p>

上色机翼、镀铬机身和木质桨叶使用不同的表面参数。俯看能对照上下翼的跨度和条纹位置。

Compare the two wingspans and tapered tips from above. The stripes follow the wing sections.

### 产品设计 · 便携收音机 / Product design · Portable radio

[radio.rs](./src/radio.rs)

<p align="center">
  <a href="./media/radio-0.jpg"><img src="./media/radio-0.jpg" width="49%" alt="便携收音机，主视角 / Portable radio, main view"></a>
  <a href="./media/radio-1.jpg"><img src="./media/radio-1.jpg" width="49%" alt="便携收音机，第二机位 / Portable radio, alternate view"></a>
</p>

在同一束光下比较胡桃木纹、青绿亮漆和金属滚边。刻度、指针和旋钮可独立调整。

Compare walnut grain, enamel and metallic trim under the same light. The needle and dial marks are independent parts.

## Reproduce

从仓库根目录运行。第一条命令生成十四个场景、六份材质对照工程和一个批处理清单。第二条渲染小熊猫的两台机位，输出静态 `Plant.glb`、检查记录和两张 16 位 PNG。第三条渲染六种材质对照。每次运行请使用新目录。

Generate fourteen scenes and the material tests from the repository root. Render one scene or run the comparison batch with a [local native build](../../docs/guides/native.md). Rendering requires Vulkan hardware ray tracing and support for `studio`, `views` and `batch`. Use fresh output directories.

```powershell
cargo run --locked --release --manifest-path examples/six/Cargo.toml -- six-projects
.\dist\native\tuligo-native.exe studio six-projects/panda.json panda-take --json
.\dist\native\tuligo-native.exe batch six-projects/materials.json material-takes --json
```

场景名 / Scene names · `panda` · `watch` · `villa` · `guitar` · `valley` · `flacon` · `plane` · `radio`

主图与第二机位使用 Waterframe，每像素 192 次采样。材质对照每张 960 × 720，每像素 96 次采样。使用 JSON 工程复现程序纹理和灯光，单独打开 GLB 只显示基础材质。尺寸为创作设定。

Waterframe rendered the pairs at 192 samples per pixel and the 960 × 720 material tests at 96. Use the JSON projects for procedural textures and lighting. The standalone GLBs carry base materials. All dimensions are illustrative.
