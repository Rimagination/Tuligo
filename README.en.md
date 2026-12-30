<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

[简体中文](./README.md) · **English**

**Turn a brief, sketch or drawing into an editable 3D model with your AI Agent.**<br>
Check dimensions and render product close-ups or orbit videos locally.

[Quick start](#quick-start) · [Gallery](#gallery) · [Benchmarks](./docs/benchmarks/README.md) · [Requirements](#requirements)

[**0.1.0.1** · Changelog](./CHANGELOG.md) · Python 3.11+ · Rust · Vulkan · [Apache-2.0](./LICENSE)

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="Table lamp with an orange shade, brass collar and teal base"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="Fluted green planter with a band of exposed clay"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="Orange two-seat sofa with piping and a striped pillow"></a>
</p>

Build these models · [Table lamp](./examples/README.md#table-lamp) · [Glazed planter](./examples/README.md#glazed-planter) · [Fabric sofa](./examples/README.md#upholstered-sofa)

</div>

## Quick start

For a short film, describe what viewers should understand, for example “Show commuters how small this chair folds. Keep its colors.” Run `tuligo guide storyboard` for the [timing sheet](src/tuligo/references/storyboard.md). Use `tuligo direct --timeline beats.json --json` to plan preview frames, add `--video-plan plan.json` to sample real camera poses, or compare edits with `--previous old-beats.json`. These commands plan the edit without rendering or approving it.

Start with `tuligo direct --json` for a compact host contract, example arguments and next steps. Use `--goal visual` with an explicit art direction for shot reviews or `--goal reference` for evidence checks. The host selects a look from context, independently of geometry detail and output quality. See [shot planning](src/tuligo/references/direct.md).

For editable characters, [organic modeling](src/tuligo/references/organic.md) adds curved profiles, surface attachments, conforming patches and mirrors. Use `fusion` to join selected parts into one closed skin. Run `tuligo organic` to fit locked views and test landmarks, visibility and contact.

Run `tuligo softbody` to press a welded skin, guide a crease and measure recovery. Use `subsurface` in [render settings](src/tuligo/references/render.md) to trace light through individual skin materials.

### Creative modeling · Design a planter with an AI Agent

[Connect Tuligo](./docs/guides/agent.md) and describe the result you want.

> Design a green ceramic planter with a rounded lip and a strip of bare clay at the base. Give me a product shot close enough to see the glaze.

You choose the modeling detail, style and render quality. Your AI Agent asks about missing preferences one at a time.

### Precision modeling · Check a lamp in three commands

Run these from the repository root with Python 3.11+. The lamp example runs on the CPU without a GPU or an AI service.

```sh
python -m pip install -e .
tuligo model examples/lamp/model.json lamp.glb --json
tuligo inspect lamp.glb examples/lamp/rules.json audit.json --json
```

Open `lamp.glb` to select the shade, collar and base separately. In `audit.json`, `match: 4` means all four checks passed. [View the report](./examples/lamp/expected.json)

Raise the shade by **5 mm** and the lamp grows from 320 to 325 mm. Tuligo flags the one dimension that changed. [Try it](./examples/README.md#table-lamp)

## Gallery

Tuligo rendered each view locally. Select an image to see it at full size.

### Raspberry donut · From concept art to close-up

> Model the donut from these design views. Show the whole donut, then move in close enough to see the thickness of the icing and the crumb underneath.

<p align="center">
  <a href="./docs/media/raspberry-donut.jpg"><img src="./docs/media/raspberry-donut.jpg" width="45%" alt="Raspberry glazed donut with colored sprinkles"></a>
  <a href="./docs/media/icing-detail.jpg"><img src="./docs/media/icing-detail.jpg" width="53%" alt="Close-up of the icing edge, raspberry seeds and air pockets in the dough"></a>
</p>

### Temple of Heaven · From roofline to painted brackets

> Use the reference photos to model the three roofs of the Hall of Prayer for Good Harvests. Show the painted brackets under the eaves in detail.

<p align="center">
  <a href="./docs/media/qiniandian.jpg"><img src="./docs/media/qiniandian.jpg" width="38%" alt="Architectural study of the Hall of Prayer for Good Harvests with three blue roofs and a gold finial"></a>
  <a href="./docs/media/qiniandian-eaves.jpg"><img src="./docs/media/qiniandian-eaves.jpg" width="59%" alt="Detail study of the painted brackets and tile ends beneath the eaves"></a>
</p>

### Tsinghua University · One building, two views

> Show how the terraces step back above the courtyard. Then orbit to the other side to reveal the entrance and window layout.

<p align="center">
  <a href="./docs/media/sieeb-terraces.jpg"><img src="./docs/media/sieeb-terraces.jpg" width="47%" alt="Terraces and shading structures above the SIEEB courtyard"></a>
  <a href="./docs/media/sieeb-entrance.jpg"><img src="./docs/media/sieeb-entrance.jpg" width="50%" alt="Northwest view of the blue facade, entrance and glass curtain wall"></a>
</p>

### Dashuifa at the Old Summer Palace · Reconstruction study

> Frame the twin towers and fountain from the front, then switch to a top view to show how the pool sits in front of the stone niche.

<p align="center">
  <a href="./docs/media/dashuifa-front.jpg"><img src="./docs/media/dashuifa-front.jpg" width="56%" alt="Study of the Great Fountain, twin towers and central stone niche at Dashuifa"></a>
  <a href="./docs/media/dashuifa-plan.jpg"><img src="./docs/media/dashuifa-plan.jpg" width="41%" alt="Overhead view of the pool, stone niche and twin towers"></a>
</p>

The fountain’s water system is partly conjectural. This draft has yet to pass the L4 high-fidelity review.

## Benchmarks

From recipe to GLB, the planter took **0.607 s** and the sofa **0.621 s**. These are pre-release medians after warm-up on an RTX 4070 Laptop GPU. [Compare modeling and full render times](./docs/benchmarks/README.md)

## Requirements

- **Modeling and rendering** primarily use static GLB files. [Native tools](./examples/README.md#native-runtime) require Rust, Cargo and a linker. Material baking needs Vulkan. Path tracing requires Vulkan KHR ray tracing.
- **Export and review** use FFmpeg for video and Node.js for full glTF validation. A single photo cannot establish scale or hidden geometry. Final packaging requires [review at the chosen level](./src/tuligo/references/deliver.md).
- **External services** for AI Agents or reviews may incur charges. Obtain permission before sharing project files with third parties.

## Guides

[Precision and creative modeling](./src/tuligo/references/production.md) · [Reference fitting](./src/tuligo/references/fidelity.md) · [Incremental edits](./src/tuligo/references/iterate.md) · [Batch renders](./docs/guides/workflows.zh-CN.md) · [Python API](./src/tuligo/api.py)

[Contributing and feedback](./CONTRIBUTING.md) · [Apache-2.0](./LICENSE) · [Third-party notices](./THIRD_PARTY.md)

## About the author

<p align="center">
  <a href="https://raw.githubusercontent.com/Rimagination/easygee/main/assets/readme/author-card.webp">
    <img src="https://raw.githubusercontent.com/Rimagination/easygee/main/assets/readme/author-card.webp" width="800" alt="Rimagination · GitHub profile and contact QR codes">
  </a>
</p>

## Star History

<p align="center">
  <a href="https://www.star-history.com/?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left&amp;theme=dark">
      <img src="https://api.star-history.com/svg?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left&amp;theme=light" width="720" alt="GitHub stars over time for Rimagination/Tuligo">
    </picture>
  </a>
  <br>
  <a href="https://www.star-history.com/?repos=Rimagination%2FTuligo&amp;type=date&amp;legend=top-left">Explore the interactive chart</a>
</p>
