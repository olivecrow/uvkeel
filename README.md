# UVKeel

**Beta · Rust + C ABI · CPU · MIT**

[Windows x64 download](https://github.com/olivecrow/uvkeel/releases/tag/v1.0.0-beta.1) · [Integration guide](docs/integration.md) · [Comparison notes](docs/measurements.md)

UVKeel turns triangle meshes into UV charts, packs those charts into an atlas and checks the coordinates that will actually be stored. Call it from Rust or pass buffers through the C interface. No editor, graphics device or running service is required.

![The atlas example packs twelve panels into a 512 by 512 tile and checks the result after rounding.](docs/atlas.svg)

## Try the atlas example

From a source checkout with Rust 1.94.1 or newer, run

```sh
cargo run --release --locked --example atlas
```

The [example](examples/atlas.rs) unwraps twelve panels, packs their islands and converts the UVs to 32-bit floats. It converts those stored values back to pixels before checking the result. The Windows x64 beta produced

```text
12 charts, 24 triangles, 4 px padding, 76.10% fill
overlaps=0 padding_violations=0 collapsed=0 outside=0 incomplete=false
```

Use `-- --plot` to print the triangle coordinates. The layout can vary with the search budget. A successful audit requires a complete check and zero violations.

## Choose your starting point

| You have | Use | Result |
| --- | --- | --- |
| Triangle corners in 3D | [Unwrap](src/unwrapping/mod.rs) | Local UVs in corner order and one chart ID per triangle |
| An indexed mesh with explicit seams | [Map](examples/manual_seam.rs) | Per-corner UVs, chart assignments and mapping statistics |
| Existing islands | [Pack](src/packing/mod.rs) | A rotation, uniform scale and offset per chart |
| A finished atlas | [Validate](src/validation.rs) | Overlaps, insufficient gaps, collapsed faces and bounds violations |

For an existing layout, packing retains each island’s internal shape. For a new layout, mapping also supports planar, box, cylindrical and spherical projection, quad strips, density adjustment, trim placement and intentional stacks.

## Use the library

**Rust** — Point your project at the checkout. The package name is `uv-tools` and the crate is `uv_tools`.

```toml
[dependencies]
uv-tools = { path = "../uvkeel" }
glam = "0.30"
```

**C or C++ on Windows x64** — Extract the release, open an x64 MSVC developer prompt in its root and run

```bat
cl /nologo /Iinclude examples\validate.c uv_tools.dll.lib
validate.exe
```

Expect `UVKeel ABI 0x00010002, triangle check 0`. The [header](include/uv_tools.h) and [caller](examples/validate.c) use the existing `uv_tools.dll` ABI. The download is a library. Hosts supply mesh data and own file import and export.

## Measurements

In a [historical comparison](docs/measurements.md), an earlier Rust packer achieved higher median fill than UVPackmaster3 CUDA on three of four fixed layouts at a measured 4 px margin. CUDA led on the 1,215-island layout. The study used two source meshes and a previous build. It does not establish a performance ranking for this beta.

## Limits

- One packing request targets a single rectangular atlas. Choose a separate policy for deliberately stacked or tiled UVs.
- Up to 500,000 triangles and 65,536 packing charts per request. Search budgets affect the solution and elapsed time.
- The published native package targets Windows x86-64 MSVC. Other platforms have no verified binary in this release.

[MIT license](LICENSE) · [Third-party notices](THIRD-PARTY-NOTICES.txt)
