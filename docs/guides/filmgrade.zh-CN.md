# Waterframe 从布光到调色

做同机位对照时，分别保留上一版、重布光后的未调色帧、本版成片。只比较后两张才能判断调色本身的贡献。灯下有没有投影、墙缝有没有深度、倒影是否随波面运动，先在未调色帧里检查。

## 让天光、太阳和水面分别可控

下面的片段可合入使用实测天空和 `river` 水面的 Waterframe 美术配置。之前的场景可以继续使用原配置。

```json
{
  "field_sky": 1.54,
  "field_relight": {
    "sun_rgb": [1.0, 0.569, 0.269],
    "sky_rgb": [0.252, 0.492, 0.698],
    "horizon_rgb": [0.296, 0.332, 0.369],
    "horizon_glow": 0.49
  },
  "sun_angle": 2.14,
  "direct": 8.76,
  "swell_m": 0.045,
  "wind_rows_m": 0.027,
  "wind_heading_deg": 79,
  "water_lights": {
    "bounds_m": [-210, -270, 210, -53.5],
    "z_m": -2.5,
    "roughness": 0.054,
    "lamps": [
      {"position_m": [16.511, -52.79, 4.54], "intensity": [39, 16.926, 4.641]}
    ]
  }
}
```

- `field_relight` 压低天空贴图原有的太阳亮斑，保留云层明暗。新日轮跟随镜头的 `azimuth_deg` 和 `elevation_deg`。外滩案例使用 −37° 和 16.5°。用 `direct` 调整积分强度，用 `sun_angle` 调整日轮直径和半影，范围为 0.4° 到 70°。请配合正值 `field_sky` 使用，勿和 `softboxes` 同开。
- `wind_rows_m` 控制定向短波的高度系数，叠加在正值 `swell_m` 上。风向从世界坐标 +X 轴向 +Y 轴计角。每帧在 `look.wave_time_s` 写入以秒为单位的绝对时间。水面位移和法线使用同一组波。
- `water_lights` 在色调映射前，按像素深度、波面法线和岸灯位置计算局部高光。范围为 `[x_min, y_min, x_max, y_max]`，高度和灯位使用世界坐标米，RGB 强度为相对值。只适用于水平开放水面。此项没有求解水面到灯具的二次遮挡，靠船处和硬质岸边需要复核。它只补水上的高光，场景中仍需建灯。

## 导出可复用的调色表

把下列示例存为 `look.json`。曲线在 0 到 1 之间等距取样，输出单调递增。阴影、中间调和高光使用 RGB 偏移。`warm` 和 `cool` 分别调节暖色和冷色区域，`amount` 调节整体比例。空对象或 `amount` 为 0 时输出恒等变换。

```json
{
  "curve": [0.016, 0.116, 0.222, 0.335, 0.49, 0.658, 0.818, 0.936, 0.992],
  "shadows": [-0.005, 0.016, 0.034],
  "midtones": [-0.021, 0.005, 0.027],
  "highlights": [0.036, 0.009, -0.010],
  "saturation": 1.01,
  "warm": 0.37,
  "cool": 0.60,
  "amount": 1
}
```

从仓库根目录运行以下命令。标准输出是文本格式的 49³ LUT。Windows PowerShell 5.1 需显式选择 ASCII 编码保存文本。

```powershell
cargo run --release --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml --bin filmgrade -- look.json cube | Set-Content -Encoding ascii look.cube
```

将 LUT 放在色调映射之后，使用四面体插值。直接处理像素时用 `filmgrade look.json bgr`。它从标准输入读连续、全范围、8 位 BGR 像素，向标准输出写同格式数据。视频解码和回写要显式核对色彩矩阵与范围。这里用的是显示端 RGB，不能直接套在线性 HDR 数据上。

## 在制作展示中表现调色

1. 保留构图、快门和时码完全相同的两个版本，逐帧配对。移动分界线时只改变左右覆盖范围。
2. 用分屏后的画面计算 RGB 分量波形，用未调色输入计算直方图。色轮和曲线读取同一份调色参数。让面板在镜头运动中退出，留出完整无遮挡的成片。
3. 对运动主体做二次调色时，优先使用物体遮罩或随模型变形的投影。检查遮挡、透光、字迹和运动边缘。局部调色无法写进一份全局 LUT。
