# Three reproducible product examples

Run commands from the repository root. Use a fresh output path for every rerun. The files here describe shapes, materials and lights. They need no online model service. The previews are Tuligo's own `frame1-view.jpg` files. The rendered 16-bit images are saved as `rounds/frame1.png` in each photo directory.

## Table lamp

[Assembly](lamp/model.json) · [Dimensions](lamp/rules.json) · [Example audit](lamp/expected.json)

```sh
python -m pip install -e .
tuligo model examples/lamp/model.json lamp.glb --json
tuligo inspect lamp.glb examples/lamp/rules.json audit.json --json
```

The first command installs the Python CLI. The next two use CPU geometry only. This is a shape study of a lamp, with no wiring or light source inside it. Its three named meshes use metres and Z-up design coordinates. The reference drawing for this example is the following dimension schedule, with 0.1 mm tolerance on each declared measurement.

| Ref | Design requirement | Rule |
| --- | --- | --- |
| A | Bottom of the green base at table level | `base-on-table` |
| B | Brass collar 46 mm across and 16 mm tall | `collar-size` |
| C | Shade 280 mm across and 100 mm tall | `shade-size` |
| D | Top of the shade 320 mm above the table | `overall-height` |

The example has 3 meshes and 93,440 triangles. Compare the four rule states and the counts in the audit. A file hash can change across platforms. To see a failed check, change the shade's Z origin in a **copy** of the assembly from 0.220 to 0.225 and build into a new GLB. The unchanged rules should flag `overall-height` and return exit code 2. Tolerances, sources and required rules belong to the design.

## Native runtime

For the remaining commands, install the Rust toolchain with Cargo and a platform linker. Fetch the locked dependencies once with network access. Tuligo subsequently builds the native tools offline. The sources include compiled SPIR-V. A normal run does not need the Slang compiler.

```sh
cargo fetch --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml
tuligo preview lamp.glb lamp-preview.png --width 768 --json
```

The orthographic preview uses a software rasterizer. Product photos below require Vulkan KHR ray tracing. The two native recipes also use Vulkan for material baking. The tested system was Windows with an RTX 4070 Laptop GPU. A successful environment check alone does not demonstrate that the GPU can render a frame.

```sh
tuligo trace lamp.glb lamp-photo --shot examples/lamp/shot.json --art examples/lamp/art.json --width 768 --spp 384 --json
```

[View the lamp](../docs/media/lamp.jpg)

## Glazed planter

[Geometry and material recipe](planter/recipe.json) · [Camera](planter/shot.json) · [Lighting](planter/art.json)

```sh
tuligo forge examples/planter/recipe.json planter-build --gpu-mesh --verify --json
tuligo trace planter-build/model-0000.glb planter-photo --shot examples/planter/shot.json --art examples/planter/art.json --width 768 --spp 384 --json
```

Check the curl of the lip and the change from glaze to exposed clay. The reference build has two parts and 89,344 triangles. [View the planter](../docs/media/planter.jpg)

## Upholstered sofa

[Geometry and material recipe](sofa/recipe.json) · [Camera](sofa/shot.json) · [Lighting](sofa/art.json)

```sh
tuligo forge examples/sofa/recipe.json sofa-build --gpu-mesh --verify --json
tuligo trace sofa-build/model-0000.glb sofa-photo --shot examples/sofa/shot.json --art examples/sofa/art.json --width 1152 --spp 384 --json
```

The build contains 29 parts and 612,624 triangles. Look for the welt under the seam and the folds on each pillow. [View the sofa](../docs/media/sofa.jpg)

For the two native builds, check `report.json` for `verified`, `frames[0].gpu_parts`, `triangles` and `sha256`. The GPU mesh path applies to supported unmodified surfaces on capable devices. Other parts use CPU geometry. Verification performs an independent rebuild. These examples contain the real model inputs, without the original study's full evidence folders. Review status is tied to an individual build.

[Benchmark protocol](../docs/benchmarks/README.md) · [English home](../README.en.md) · [中文首页](../README.md)
