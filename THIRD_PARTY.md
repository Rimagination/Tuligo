# Third-party code and assets

The [Apache-2.0 license](LICENSE) covers Tuligo's own code. Keep the following license texts and notices with the corresponding files when redistributing them. The project-level [NOTICE](NOTICE) supplements the individual notices.

## Code included in this tree

| Source | Where it is used | Terms and provenance |
| --- | --- | --- |
| [Grid4D](https://github.com/Mitsislav/Grid4D) | Bend, twist, taper and bulge modifiers | [MIT](src/tuligo/engine/runtime/src/integrations/Grid4D.LICENSE) |
| [clide3d](https://github.com/addamb/clide3d) | Sculpting brush falloff | [MIT](src/tuligo/engine/runtime/src/integrations/clide3d.LICENSE) |
| [Vork](https://github.com/voyager-so/vork) | Easing, OIDN bindings and Windows Vulkan interoperability | [MIT](src/tuligo/engine/runtime/src/integrations/vork.LICENSE) |
| [pbrt-v4](https://github.com/mmp/pbrt-v4) | Rust camera sampling and a modified Slang reconstruction filter | [Apache-2.0](src/tuligo/engine/runtime/src/integrations/pbrt.LICENSE) |
| [Khronos glTF Validator](https://github.com/KhronosGroup/glTF-Validator) | Bundled JavaScript validator, version 2.0.0-dev.3.10 | [Apache-2.0](src/tuligo/engine/validator/LICENSE) and [Dart notices](src/tuligo/engine/validator/NOTICES) |

For source paths, upstream commits or blob identifiers and the scope of each adaptation, see [integrations.json](src/tuligo/engine/runtime/src/integrations/integrations.json). Python dependencies are listed in [pyproject.toml](pyproject.toml) and Rust dependencies in [Cargo.lock](src/tuligo/engine/runtime/Cargo.lock).

## Native design references

The following projects informed independent implementations in Tuligo. Their source code is not bundled with these features.

- The procedural finish pass draws on [Material Maker's PBR channel layout](https://rodzill4.github.io/material-maker/doc/node_material.html), [Blender's selection-based material assignment](https://docs.blender.org/manual/en/5.0/modeling/geometry_nodes/geometry/material/set_material.html) and [Mitsuba's reference fitting example](https://mitsuba.readthedocs.io/en/stable/src/inverse_rendering/gradient_based_opt.html). Tuligo uses independent field functions and an affine fit to diffuse swatch quantiles. It does not run a differentiable renderer or load those applications.

- Ashlar's [facade layout](https://github.com/JedimEmO/ashlar/blob/main/crates/ashlar/src/facade.rs), [door and window specifications](https://github.com/JedimEmO/ashlar/blob/main/crates/ashlar/src/floorplan.rs) and [level of detail](https://github.com/JedimEmO/ashlar/blob/main/crates/ashlar/src/lod.rs) informed the Midtown component library, separate wall openings and infills, and detail selection before meshing. Tuligo builds rectangular wall patches directly in Rust and uses its own camera-dependent thresholds.
- Quick3D's [scene diagnostics](https://github.com/quickagent-lab/quick3d/blob/main/crates/qa-3d-core/src/diagnostics/scene_lint.rs) and [surface queries](https://github.com/quickagent-lab/quick3d/blob/main/crates/qa-3d-core/src/spatial/surface.rs) informed the optional contact graph and proximity checks.
- Aztek's [Harold](https://github.com/srlegrand/Aztek/blob/main/docs/HAROLD.md), [film](https://github.com/srlegrand/Aztek/blob/main/crates/aztek_render/src/film.rs) and [output](https://github.com/srlegrand/Aztek/blob/main/crates/aztek_render/src/output.rs) informed the separation of display and data channels. Tuligo uses the [exr crate](https://crates.io/crates/exr/1.74.2) (BSD-3-Clause) for OpenEXR I/O.

- Aztec 2009's [component editing](https://github.com/DarthReaver/Aztec2009/blob/main/src/geo/edit.rs) and [history](https://github.com/DarthReaver/Aztec2009/blob/main/src/dag/history.rs) informed the separation of selections and ordered edits.
- Stream's [graph evaluator](https://github.com/opencodepers/Stream/blob/main/src/graph.rs) informed input version tracking and shared cached results.
- OxyBrush's [history](https://github.com/crisprintsstuff/OxyBrush/blob/main/crates/oxy-history/src/lib.rs) and [MCP integration](https://github.com/crisprintsstuff/OxyBrush/blob/main/crates/oxy-mcp/src/lib.rs) informed the shared session and undo boundaries. Tuligo shares whole primitive results across revisions.

## Materials and environment assets

- Poly Haven [Wood Table 001](https://polyhaven.com/a/wood_table_001) and [Rough Linen](https://polyhaven.com/a/rough_linen), [CC0 1.0](https://polyhaven.com/license). The lamp examples use the original 1K diffuse, OpenGL normal and roughness JPEGs. [Source URLs and checksums](src/tuligo/assets/finish) accompany the images.

- [MakeHuman II hm08](https://github.com/makehumancommunity/makehuman2/tree/4f00e666181d086b9e5717eb222e6388a7631920/data) base mesh, skeleton and weights, © Data Collection AB, Joel Palmius and Jonas Hauquier, [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). The embedded `hm08.zlib` contains transformed geometry, surface groups, landmarks and reduced vertex influences. [Bake script and source checksums](scripts/bake-human.py). The independent Tuligo integration draws on [Bevy Human](https://github.com/jCzachor6/bevy-human/tree/main/crates/human_core) for separating recipe, body and fitted skeleton, and [Anny-rs](https://github.com/ztripez/anny-rs/blob/main/src/models/full_model.rs) for separating rest shape from pose.

- The native editing benchmark uses [BoxTextured](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/BoxTextured), © 2017 Cesium, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The example modifies geometry and preserves the embedded image. Logo © 2015 Cesium.

- [MaterialCraft](https://github.com/storytold/materialcraft) recipes and baked engineering textures use the upstream [MIT](src/tuligo/assets/materialcraft/LICENSE-MIT) or [Apache-2.0](src/tuligo/assets/materialcraft/LICENSE-APACHE) terms. See [NOTICE](src/tuligo/assets/materialcraft/NOTICE), [upstream attribution](src/tuligo/assets/materialcraft/ATTRIBUTION.md) and the [baked map catalog](src/tuligo/assets/engineering/catalog.json). The upstream inventory also mentions files outside the subset distributed here.
- Resource-specific terms are retained for [blue noise](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_BLUE_NOISE.txt), [Hosek and Wilkie](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_HOSEK_WILKIE.txt) and [Nick Rose](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_NICK_ROSE.txt).
- [Poly Haven](https://polyhaven.com/license) environment maps, plants and surface textures are recorded as CC0-1.0 in the [base catalog](src/tuligo/assets/catalog.json) and [field catalog](src/tuligo/assets/field43/catalog.json). These files are kept intact for offline use and hash verification.

## Separate software

Blender is used in comparison experiments. The OIDN runtime, Sculta, FFmpeg, Node.js, Slang compiler and GPU drivers are supplied separately. The example images were rendered locally with Tuligo. The author card is linked from Rimagination's EasyGEE project.
