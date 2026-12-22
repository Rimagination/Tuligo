# 原创产品的 FILM 建模与 Q4 静帧

这组实验使用 Tuligo 的创意路线。花盆和沙发沿用示例尺寸，造型基准来自独立绘制的正立面和俯视图或侧视图。设计稿只约束本次创作，不能证明实物尺寸、历史原貌或生产工艺。

## 复现

使用安装了当前源码的 Python、Pillow、NumPy 和 Tuligo 的本机 Vulkan 运行环境。在项目根目录用 PowerShell 执行。每次使用新的项目目录，保留旧版资料与决定。

```powershell
$env:TULIGO_LAB = Join-Path $env:LOCALAPPDATA ('Tuligo/film-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
python experiments/film_study/plates.py
python experiments/film_study/contracts.py
python experiments/film_study/render.py v1
```

1. `plates.py` 先行绘制并登记设计图，不读模型或渲染。继续前核对原图与透明区域，包括盆底孔和沙发悬空区。
2. `contracts.py` 固定需求、量测项、局部阈值和镜头。只可复现这里已经确认的产品摄影实验，其他用户需求要另行确认。
3. `render.py` 生成与复测 GLB，制作主图和同机位降噪前后裁切，并从同一 GLB 做独立复原检查。主图宽 2560 像素，768 spp。复原镜头最高 512 spp，自适应采样的实际统计见各自的 receipt.json。可在标签后指定 planter 或 sofa。修改后带上 `--previous v1 --changes "说明发生的变化"`，使用新标签保留前版。
4. 可选的 `study.py 标签 sofa` 用 864 像素快速检查，`proof.py sofa 标签` 以交付尺寸检查三台相机。两者都只产生试样。
5. 把每版 `revision/observations.json` 和 `review.json` 分别复制后逐项记录观察。检查设计对比、局部差异、原尺寸裁切和侧背面，结合实际装配判断每个交叉提示。任何返修都保留原结论。按 `tuligo guide deliver` 运行 accept、deliver --check、deliver --output。脚本不会自动通过复核。

## 观察范围

- 青釉花盆采用独立露胎圈足和中空釉身。由轴向截面控制口沿、内壁和底座。测量项目包括中心孔通透性和孔外底部的连续性。
- 双人沙发有独立双座、双靠背、扶手、靠枕、木框和四只偏轴腿。滚边与针脚为三维几何，经纬纹理由 GPU 生成。靠枕压陷使用预设形变，软包与针线允许有局部嵌合。模型仅用于静态展示和特写，未模拟受力、弹性回弹或可拆装工艺。
- 轮廓交并比只描述对应角度的投影。平缓区域残差也可能包含材质细节。两者都需要结合原尺寸镜头与独立设计图复核。
