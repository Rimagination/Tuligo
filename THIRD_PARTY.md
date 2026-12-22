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

## Materials and environment assets

- [MaterialCraft](https://github.com/storytold/materialcraft) recipes and baked engineering textures use the upstream [MIT](src/tuligo/assets/materialcraft/LICENSE-MIT) or [Apache-2.0](src/tuligo/assets/materialcraft/LICENSE-APACHE) terms. See [NOTICE](src/tuligo/assets/materialcraft/NOTICE), [upstream attribution](src/tuligo/assets/materialcraft/ATTRIBUTION.md) and the [baked map catalog](src/tuligo/assets/engineering/catalog.json). The upstream inventory also mentions files outside the subset distributed here.
- Resource-specific terms are retained for [blue noise](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_BLUE_NOISE.txt), [Hosek and Wilkie](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_HOSEK_WILKIE.txt) and [Nick Rose](src/tuligo/assets/materialcraft/sbs/resources/LICENSE_NICK_ROSE.txt).
- [Poly Haven](https://polyhaven.com/license) environment maps, plants and surface textures are recorded as CC0-1.0 in the [base catalog](src/tuligo/assets/catalog.json) and [field catalog](src/tuligo/assets/field43/catalog.json). These files are kept intact for offline use and hash verification.

## Separate software

Blender is used in comparison experiments. The OIDN runtime, Sculta, FFmpeg, Node.js, Slang compiler and GPU drivers are supplied separately. The example images were rendered locally with Tuligo. The author card is linked from Rimagination's EasyGEE project.
