# Contributing to Tuligo

## Report a problem

Use the repository's Issues tab. Include the output of `tuligo --version`, the failing command, the input format and the smallest shareable recipe or rule set. Describe the expected and actual measurements. For rendering issues add the GPU, operating system, driver version and a relevant crop. Remove personal paths, credentials, private references and customer data.

## Check a change

Install from a checkout using Python 3.11 or later. Run the [lamp example](examples/README.md#table-lamp) for a quick check. For the broader test suite prepare the native dependencies first. Some cases depend on external tools or a compatible GPU.

```sh
python -m pip install -e .
cargo fetch --locked --manifest-path src/tuligo/engine/runtime/Cargo.toml
python -B -m unittest discover -s tests
cargo test --locked --offline --manifest-path src/tuligo/engine/runtime/Cargo.toml --release --bin waterframe
```

Set `TULIGO_TEST_GPU=1` only on a suitable Vulkan machine. The Windows CUDA interoperability test additionally reads `TULIGO_TEST_OIDN`, an absolute path to a trusted OIDN library. Keep machine-specific paths out of the repository. The [shader build script](src/tuligo/engine/runtime/compile-shaders.ps1) is for changes to the bundled shaders.

## Propose a change

- Keep the change focused and state which commands you ran. Distinguish rendered examples from design references. Include source and permission information for new assets.
- If a CLI option, a quick-start result or a requirement changes, update both [Chinese](README.md) and [English](README.en.md) entry points.
- Preserve third-party notices and keep historical measurements tied to their original inputs. Use a new run for each performance claim. A rerun requires its own review.
- Keep build products, local projects and assessment archives outside the source tree. The small documentation previews and recorded examples under `docs/` and `examples/` are intentional.

## Record a release

Describe user-visible changes under an `Unreleased` heading in [CHANGELOG.md](CHANGELOG.md). When preparing a release, give the entry its numeric version and list new features, fixes and any migration steps. Add the release date once published. Keep the [pre-release history](docs/history.md) separate.

Use the same version in `pyproject.toml`, `src/tuligo/__init__.py`, the Waterframe package in Cargo.toml and Cargo.lock, all three plugin manifests and both READMEs. Run `python -B -m unittest discover -s tests -p test_cli.py` to check them together. Prefix the Git tag with `v`. Leave archived run IDs, data schema revisions and independent dependency versions intact.

On Windows x64, run `./scripts/build-native.ps1 -Offline` and `./scripts/test-native.ps1 -Gpu` with the release sources and a compatible GPU. From the clean release commit run `python scripts/package-release.py` with Python 3.11+, pip, setuptools 77+ and wheel. It packages the native executable, Python wheel, source, portable skill, client plugins and standalone updater under `dist/release-VERSION`. Verify the SHA-256 sums against the uploaded assets before marking the release latest. Keep the updater filename stable and test older clients against new package layouts before changing them.
