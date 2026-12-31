# 露弥 · Tuligo 角色面部示例

原创的静态头肩像。Rust 直接生成脸部曲面、眼睑、嘴唇、卷发、服装与饰品，并在内存中生成皮肤、眼睛和发束的颜色贴图。无需沈砚基模、照片或推理权重。眼球采用随眼眶外形变化的可见曲面，虹膜画在曲面的 UV 上。发型由多束曲面组成。头肩底部开口，模型适合观察和渲染，未制作骨骼、表情或适合打印的封闭实体。

从 Tuligo 根目录运行以下命令，可把模型重新生成到独立目录。

```powershell
cargo run --release --locked --manifest-path src/tuligo/engine/portrait/Cargo.toml --features sculpt --example lumi -- output/lumi-rebuild
```

- `Lumi.glb` 含材质和配饰，可单独带走。
- `Clay.glb` 保留五官与颈部，移除头发、配饰和衣领。
- `Studio.glb` 附加摄影棚背景，仅用于前三个镜头。
- `main.rs` 定义五官和皮肤，`styling.rs` 定义造型，`geometry.rs` 生成曲面和 GLB，几何参数单位为毫米。

本次输出在 `output/lumi`。双击 `view.html` 即可在本地查看，离线图和 GLB 下载链接使用同目录文件。光追图使用 Tuligo Native 的 trace 命令。每个机位均保留同名的 `-shot.json` 和 `-art.json`。镜头参数如下。

| 名称 | 资产 | 宽 × 高 | SPP |
|--|--|--|--|
| Lumi | Studio | 1000 × 1180 | 624 |
| Front | Studio | 820 × 968 | 300 |
| Angle | Studio | 800 × 944 | 288 |
| Profile | Lumi | 684 × 808 | 224 |
| Sculpt | Clay | 736 × 868 | 240 |

```powershell
$d = "output/lumi"
./dist/native/tuligo-native.exe trace "$d/Studio.glb" "tmp/lumi-repro" --shot "$d/Lumi-shot.json" --art "$d/Lumi-art.json" --width 1000 --height 1180 --spp 624 --no-floor --json
./src/tuligo/engine/portrait/examples/lumi/make-view.ps1 -OutputDir $d
```

渲染目录需要使用新路径。预览页固定嵌入构建时的彩色模型，修改后需重新运行 make-view.ps1。
