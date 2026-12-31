# 沈砚人像示例

从已有的两份 MediaPipe 测量结果生成静态头肩模型。在项目根目录用 PowerShell 运行。保留原来的 reconstruction 目录，将输出写入另一个目录。

```powershell
$yan = Join-Path $HOME 'Tuligo/xianxia/Yan'
python -B examples/human/portrait/portrait.py "$yan/reconstruction" "$yan/studio" `
  --exe ./dist/native/tuligo-native.exe --build --preview --views `
  before/10/800/176 Yan/10/800/176 Yan/48/672/150 Yan/-32/672/150 `
  Yan/0/720/164 eyes/0/1024/214 clay/65/640/136 left/0/560/116 right/0/560/116 `
  Yan/87/560/118 Yan/148/560/118 Yan/180/560/118
```

只导出模型时保留 `--build` 即可。已有模型可以省略 `--build` 重新出图。每项视图使用 `模式/角度/宽度/每像素采样数`，另有 `detail` 面部特写模式。预览页内嵌 GLB，离线渲染图和模型下载链接依赖同目录的文件。打开 `view.html` 即可检查。选「材质」后拖动旋转，滚轮缩放。

## 数据和实现

- 输入目录需要原始测量 `measurements.npz`、补光参考 `skin.png` 和对应测量 `skin.npz`、MediaPipe 的 `canonical_face_model.obj`。旧版对照另需原始 `Yan.glb`。原始图与测量文件保留在本地项目中。
- `scaffold.py` 使用这个角色的标定和 Google MediaPipe 规范脸拓扑，延伸下颌、颈部和后脑，生成发束、耳朵、衣领和 GLB。坐标和发型导向曲线针对本例，其他角色需要重新标定。
- `portrait.py` 从未被五官和头发遮挡的面部顶点拟合低阶光照，再将有界的校正量投回 UV。该近似保留部分原始阴影。颈部沿用同一张皮肤图和材质，接缝共享法线和 UV。
- `material.rs` 用标准库生成基础色、粗糙度、切线空间法线、发丝透明度和虹膜纹理。粗糙度和毛孔为程序化估计。输入输出格式见文件头。
- `eyes.py` 从两个开口构造眼睑边缘、睫毛、巩膜、虹膜、瞳孔和凸角膜。离线图在同名 JSON 中记录灯光、相机、皮肤散射和角膜折射设置。其他查看器使用透明角膜近似。
- `viewer.html` 读取 GLB 的切线和 `KHR_materials_anisotropy`，实时计算头发方向性高光。此次 Waterframe 离线图用透明覆盖和方向性法线表现发丝，和浏览器中的各向异性 GGX 有差别。素模去掉发型、服装、透明角膜和睫毛，保留眼球及眼睑。
- 同机位比较使用相同的灯箱、镜头、采样数和背景。计时从启动 trace 到进程退出，包含读入和 PNG 写盘，不计模型生成和摄影棚装配。耗时可能随机器负载变化。

验证环境使用 Windows、Python 3.11.9、NumPy 2.4.6、SciPy 1.17.1、Pillow 12.2.0、rustc 1.95.0 和 Tuligo Native 0.2.1。
