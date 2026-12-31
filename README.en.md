<div align="center">

<img src="./docs/media/tuligo.svg" width="88" alt="Tuligo">

# Tuligo

[简体中文](./README.md) · **English**

**Build, edit and check 3D models locally with an AI agent.**<br>
Start with a description, reference images or a dimensioned drawing. Keep the model parameters and export a GLB, a still image or an animation.

[Quick start](#quick-start) · [Gallery](#gallery) · [Benchmarks](./docs/benchmarks/README.md) · [Requirements](#requirements)

[Download **0.3.0**](https://github.com/Rimagination/Tuligo/releases/tag/v0.3.0) · [Changelog](./CHANGELOG.md) · [Connect an agent](./docs/guides/agent.md) · [Automatic updates](./docs/guides/agent.md#auto-update) · [Apache-2.0](./LICENSE)

</div>

<div align="center">

<a href="./examples/six/classics.md"><img src="./examples/six/classics.jpg" width="98%" alt="Monkey King textile toy, Galaxy SOHO-inspired courtyards, celadon bowl, violin, Red Fuji landscape and astronomical dial"></a>

[Six designs and their sources](./examples/six/classics.md) · [Five views](./examples/six/modes.md) · [More models](./examples/six/README.md) · [One model, six finishes](./examples/six/README.md#materials) · [Reproduce in Rust](./examples/six/classics.md#reproduce)

</div>

Tuligo stores shapes, part positions and materials in readable JSON files. Ask an agent to change one value or edit the file and rebuild from the command line. For example, raise a lamp shade by 5 mm, leave the base and collar in place, then check whether the lamp still fits its height limit.

## What can you do with Tuligo?

| Goal | Try this |
| --- | --- |
| Design objects and furniture | Edit a [planter profile](./examples/README.md#glazed-planter) or change the fabric on a [sofa](./examples/README.md#upholstered-sofa). Compare materials from the same angle. |
| Model buildings and sites | [Fit a silhouette](./docs/guides/native-fit.md) and check proportions from a second view. Use the SDK to draw a [landscape plan](./src/tuligo/references/landscape.md) over a site image. |
| Verify dimensions | Set tolerances on sizes and elevations. Read [individual results](./examples/lamp/expected.json) or [trace measurements to drawings](./src/tuligo/references/engineering.md). |
| Create characters | Join [organic surfaces](./docs/guides/native.md), [bind a skeleton](./docs/guides/native-rig.md), [check foot contact](./docs/guides/native-gait.md) and export an animated GLB. |
| Render stills and animation | Use Waterframe, the Rust and Vulkan renderer, to compare [materials and lighting](./docs/guides/native-materials.md), render a product shot or [edit multiple shots with audio](./docs/guides/native-assembly.md). |

## Quick start

### Design with an AI agent

[Connect Tuligo to Codex or Qoder](./docs/guides/agent.md). Describe the result, then tell the agent what to keep in the next revision.

> Make a green ceramic planter with a rounded lip and a strip of bare clay at the base. Give me an editable model and a product image close enough to see the glaze.

> Make the planter shorter. Keep the rim diameter, glaze and camera fixed. Show the two versions side by side.

For dimensional work, supply units and tolerances. When working from photos, ask the agent to mark estimates. A single view rarely establishes absolute scale or hidden geometry.

### Share one skill across agents

Download [tuligo-update.py](https://github.com/Rimagination/Tuligo/releases/latest/download/tuligo-update.py) and run `python tuligo-update.py enable` once with Python 3.11+. It installs the portable skill in `~/.agents/skills/tuligo` and checks stable releases daily. Point compatible agents at that directory or [choose another path, sync once or disable updates](./docs/guides/agent.md#auto-update). Install the engine separately.

### Build a lamp in three commands

Download the [Windows x64 portable package](https://github.com/Rimagination/Tuligo/releases/download/v0.3.0/Tuligo-Native-0.3.0-win64.zip), extract it and open PowerShell beside `tuligo-native.exe`. This example runs on the CPU without an AI service, Python or Blender.

```powershell
.\tuligo-native.exe model examples/lamp/model.json lamp.glb --json
.\tuligo-native.exe inspect lamp.glb examples/lamp/rules.json audit.json --json
.\tuligo-native.exe preview lamp.glb lamp.png --width 768
```

Open `lamp.png` for a preview. In `lamp.glb` you can select the shade, collar and base separately. In `audit.json`, a `summary.counts.match` value of **4** means all four checks passed.

To try a revision, copy the [model file](./examples/lamp/model.json) and change the third value of `Shade`’s `origin` from `0.220` to `0.225`. Use the copy and fresh output names. The lamp grows from 320 to 325 mm, and the [original rules](./examples/lamp/rules.json) flag `overall-height`.

An agent can start with `guide studio --json`. Append `--check --brief` to a render command to check the scene on the CPU and see the planned sample count. Remove `--check` to render.

[Build the Rust CLI from source](./docs/guides/native.md) · [Use the Python SDK](./examples/README.md#table-lamp) · [Connect via MCP](./docs/guides/agent.md)

## Gallery

Select an image to see it at full size.

### One model, five views

From left to right, **wireframe, clay, white, material and photorealistic**. Each row keeps the same model and camera. Follow the curve of the bridge in the second row, then compare the shadows underneath and reflections in the glass.

[![Aerial, plaza and Little Pilgrim in five display modes](./examples/six/modes.jpg)](./examples/six/modes.md)

Add `--mode all` to `studio` or `trace` for a comparison strip and five full-size images per camera. [Explore all six models and reproduce the views](./examples/six/modes.md)

### One red panda, six finishes

The model, lighting and camera stay fixed. Compare linen, walnut and celadon glaze in the top row with speckled stoneware, copper and polished silver in the bottom row.

[![Six material treatments on the red panda](./examples/six/materials.jpg)](./examples/six/README.md#materials)

### Home products · Table lamp, planter and sofa

<div align="center">

<p align="center">
  <a href="./docs/media/lamp.jpg"><img src="./docs/media/lamp.jpg" width="28%" alt="Table lamp with an orange shade, brass collar and teal base"></a>
  <a href="./docs/media/planter.jpg"><img src="./docs/media/planter.jpg" width="30%" alt="Fluted green planter with a band of exposed clay"></a>
  <a href="./docs/media/sofa.jpg"><img src="./docs/media/sofa.jpg" width="38%" alt="Orange two-seat sofa with piping and a striped pillow"></a>
</p>

Build these models · [Table lamp](./examples/README.md#table-lamp) · [Glazed planter](./examples/README.md#glazed-planter) · [Fabric sofa](./examples/README.md#upholstered-sofa)

</div>

### Raspberry donut · From concept art to close-up

> Model the donut from these design views. Show the whole donut, then move in close enough to see the thickness of the icing and the crumb underneath.

<p align="center">
  <a href="./docs/media/raspberry-donut.jpg"><img src="./docs/media/raspberry-donut.jpg" width="45%" alt="Raspberry glazed donut with colored sprinkles"></a>
  <a href="./docs/media/icing-detail.jpg"><img src="./docs/media/icing-detail.jpg" width="53%" alt="Close-up of the icing edge, raspberry seeds and air pockets in the dough"></a>
</p>

### Tsinghua University · From stepped terraces to the courtyard

> Look down on the stepped terraces and solar canopies of Tsinghua’s SIEEB from the south. Move to the courtyard pond to see the reflections, then look up at the blue curtain wall from the sculpture on the north plaza.

<p align="center">
  <a href="./docs/media/sieeb-terraces.webp"><img src="./docs/media/sieeb-terraces.webp" width="98%" alt="South view of SIEEB at Tsinghua University, with photovoltaic canopies and planted terraces framing the sunken courtyard"></a><br>
  <a href="./docs/media/sieeb-courtyard.webp"><img src="./docs/media/sieeb-courtyard.webp" width="44.2%" alt="Water lilies, grasses and a stepped cascade along the angular banks of the sunken courtyard pond"></a>
  <a href="./docs/media/sieeb-north.webp"><img src="./docs/media/sieeb-north.webp" width="52.8%" alt="Looking up past the Yuan sculpture on the north plaza toward the glass entrance and blue curtain wall"></a>
</p>

**Waterframe, Tuligo’s native renderer, produced all three views.** We reused the existing GLB model and surrounding scenery, then used photographs to guide camera placement, glass reflections, water ripples and light passing through leaves. Parts of the courtyard layout and entrance are estimates.

### Dashuifa at the Old Summer Palace · Reconstruction study

> Frame the twin towers and fountain from the front, then switch to a top view to show how the pool sits in front of the stone niche.

<p align="center">
  <a href="./docs/media/dashuifa-front.jpg"><img src="./docs/media/dashuifa-front.jpg" width="56%" alt="Study of the Great Fountain, twin towers and central stone niche at Dashuifa"></a>
  <a href="./docs/media/dashuifa-plan.jpg"><img src="./docs/media/dashuifa-plan.jpg" width="41%" alt="Overhead view of the pool, stone niche and twin towers"></a>
</p>

The fountain’s water system is partly conjectural. This draft has yet to pass the L4 high-fidelity review.

### The HSBC Building · No. 12, The Bund, Shanghai

**Tuligo’s Waterframe renderer produced this 68-second film.** A newspaper lifts off a boat and skims a puddle. As it slips past the lens, the building printed on the page lines up with the facade across the river.

<p align="center">
  <a href="https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4"><img src="./docs/media/hsbc-bund-12.webp" width="800" alt="Silent excerpts showing facade assembly, a bronze lion, the newspaper in flight and the riverfront. Click to download the full film with sound"></a>
</p>

**[Download the full film with sound · MP4 · 68 s · 210 MiB](https://github.com/Rimagination/Tuligo/releases/download/v0.2.0/Tuligo-HSBC-Bund-12.mp4)** · [Production notes](./docs/guides/visual-production.md) · [Water, lighting and grading](./docs/guides/filmgrade.zh-CN.md)

This interpretation draws on photographs and historical references. Some dimensions are estimates. We used Codex with Tuligo and project scripts, Sound for the score and some effects, and FFmpeg for encoding and muxing. See [open-source credits](./THIRD_PARTY.md).

## Benchmarks

From recipe to GLB, the planter took **0.607 s** and the sofa **0.621 s**. These are pre-release medians after warm-up on an RTX 4070 Laptop GPU. [Compare modeling and full render times](./docs/benchmarks/README.md)

## Requirements

- **Native Rust preview** · `tuligo-native` runs modeling, dimension checks, reference fitting, rigging and previews on the CPU. The portable package is ready to run. Building from source requires Rust, Cargo and a linker.
- **Ray tracing and video** · Waterframe requires a GPU and driver with Vulkan KHR ray tracing support. MP4 assembly also needs FFmpeg and ffprobe.
- **Python SDK** · `tuligo` needs Python 3.11+ and also provides [batch processing](./docs/guides/workflows.zh-CN.md), [soft-body deformation](./src/tuligo/references/organic.md) and [formal review](./src/tuligo/references/deliver.md). Full glTF validation requires Node.js.
- **External services** for AI agents or reviews may incur charges. Obtain permission before sharing project files with third parties.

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
