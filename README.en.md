<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

[简体中文](./README.md) · **English**

**Model, direct and render a short film locally with an AI agent.**<br>
Edit 3D models, check dimensions and run the Rust and Vulkan renderer Waterframe from a single CLI.

[Quick start](#quick-start) · [Gallery](#gallery) · [Benchmarks](./docs/benchmarks/README.md) · [Requirements](#requirements)

[Download **0.2.0**](https://github.com/Rimagination/Tuligo/releases/tag/v0.2.0) · [Changelog](./CHANGELOG.md) · [Connect Codex or Qoder](./docs/guides/agent.md) · [Apache-2.0](./LICENSE)

</div>

## The HSBC Building · No. 12, The Bund, Shanghai

**We modeled and rendered this 68-second film without running Blender.** A newspaper lifts off a boat and skims a puddle. As it slips past the lens, the building printed on the page lines up with the facade across the river.

<p align="center">
  <a href="https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4"><img src="./docs/media/hsbc-bund-12.webp" width="800" alt="Silent excerpts showing facade assembly, a bronze lion, the newspaper in flight and the riverfront. Click to download the full film with sound"></a>
</p>

**[Download the full film with sound · MP4 · 68 s · 210 MiB](https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4)** · [Production notes](./docs/guides/visual-production.md) · [Water, lighting and grading](./docs/guides/filmgrade.zh-CN.md)

| In the film | How we used Tuligo |
| --- | --- |
| **00:10** From linework to stone | Budget detail for the closest view. Check proportions in clay before applying materials. |
| **00:29** From the boat to the street | Move the camera and its target in world space, vary focal length and render waves, reflections and lighting locally in Waterframe. |
| **00:54** The near miss and reveal | Simulate a flexible sheet under wind, then check camera tracking, occlusion and how long the viewer can see the action. |

This interpretation draws on photographs and historical references. Some dimensions are estimates. We used Codex with Tuligo and project scripts, Sound for the score and some effects, and FFmpeg for encoding and muxing. See [open-source credits](./THIRD_PARTY.md).

## Quick start

Tell the agent what viewers should understand, for example “Show commuters how small this chair folds. Keep its colors.” For a revision, specify what stays fixed, such as “Keep the picture and let the last sound effect stand out.”

Plan cameras with [`tuligo direct`](./src/tuligo/references/direct.md). Use a [timing sheet](./src/tuligo/references/storyboard.md) to sample poses at key actions and on both sides of a cut. On the next pass, [`pipeline --previous`](./src/tuligo/references/production.md) can reuse eligible frames while keeping review decisions specific to each revision.

<div align="center">

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="Table lamp with an orange shade, brass collar and teal base"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="Fluted green planter with a band of exposed clay"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="Orange two-seat sofa with piping and a striped pillow"></a>
</p>

Build these models · [Table lamp](./examples/README.md#table-lamp) · [Glazed planter](./examples/README.md#glazed-planter) · [Fabric sofa](./examples/README.md#upholstered-sofa)

</div>

Start with `tuligo direct --json` for a compact host contract, example arguments and next steps. Use `--goal visual` with an explicit art direction for shot reviews or `--goal reference` for evidence checks. The agent selects a look from context, independently of geometry detail and output quality.

For editable characters, [organic modeling](src/tuligo/references/organic.md) adds curved profiles, surface attachments, conforming patches and mirrors. Use `fusion` to join selected parts into one closed skin. Run `tuligo organic` to fit locked views and test landmarks, visibility and contact.

Run `tuligo softbody` to press a welded skin, guide a crease and measure recovery. Use `subsurface` in [render settings](src/tuligo/references/render.md) to trace light through individual skin materials.

### Creative modeling · Design a planter with an AI Agent

[Connect Tuligo](./docs/guides/agent.md) and describe the result you want.

> Design a green ceramic planter with a rounded lip and a strip of bare clay at the base. Give me a product shot close enough to see the glaze.

Specify the look, detail and quality, or let the agent propose a first pass. It asks only when the answer would change the result.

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
