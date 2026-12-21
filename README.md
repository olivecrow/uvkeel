# UVKeel

**v1.0.0-beta.1 · JSON CLI, Rust and C · CPU · MIT**

[All features](docs/usage.md) · [Agent quick start](AGENTS.md#quick-start) · [CLI](docs/cli.md) · [Rust and C](docs/integration.md) · [Comparison notes](docs/measurements.md) · [Benchmarks](#packing-benchmarks)

UVKeel turns triangle meshes into charts, packs an atlas and checks the stored coordinates. Use one headless executable or call the library. No editor, graphics device or running service is required.

![The atlas example packs twelve panels into a 512 by 512 tile and checks the result after rounding.](docs/atlas.svg)

## Get the Windows CLI from a terminal

The published Windows x64 archive needs no installer. In PowerShell from an empty folder, use GitHub CLI to download this beta and verify the exact archive before extraction.

```powershell
$ErrorActionPreference = 'Stop'
$zip = 'UVKeel-v1.0.0-beta.1-windows-x86_64.zip'
gh release download v1.0.0-beta.1 --repo olivecrow/uvkeel --pattern $zip --pattern SHA256SUMS.txt
if ($LASTEXITCODE) { throw 'Download failed' }
$rows = @(Get-Content SHA256SUMS.txt | Where-Object { $_ -cmatch ('^[a-fA-F0-9]{64}\s+\*?' + [regex]::Escape($zip) + '$') })
if ($rows.Count -ne 1 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash -ne $rows[0].Substring(0,64)) { throw 'Checksum mismatch' }
if (Test-Path -LiteralPath 'UVKeel') { throw 'Choose a fresh folder' }
Expand-Archive -LiteralPath $zip -DestinationPath 'UVKeel'
Set-Location -LiteralPath 'UVKeel'
.\uvkeel.exe describe --json
```

Confirm `tool` is `uvkeel`, `release_tag` is `v1.0.0-beta.1` and `interface_version` is 1. Use the guides shipped with that build. Check discovery before using features in this checkout.

### Platform targets

Windows, macOS and Linux are development targets. Only Windows x64 has a verified binary package here. Native macOS and Linux runs are unverified. Use the locked Cargo build below on a source checkout. On macOS and Linux, run `./target/release/uvkeel describe --json` from the root. The CLI is CPU-only. The Windows DLL and its PowerShell distribution helper are optional.

### Find a feature offline

When discovery includes `documentation`, use `uvkeel describe --features --json` and `uvkeel describe --feature check --json`. See the [categorized guides](docs/usage.md) for walkthroughs. These lookups are available in the development build.

## Run a two-island job

Download the [Windows x64 ZIP](https://github.com/olivecrow/uvkeel/releases/download/v1.0.0-beta.1/UVKeel-v1.0.0-beta.1-windows-x86_64.zip) and compare its SHA-256 with [SHA256SUMS.txt](https://github.com/olivecrow/uvkeel/releases/download/v1.0.0-beta.1/SHA256SUMS.txt). Extract into a new folder. In PowerShell from that folder, run

```powershell
.\uvkeel.exe describe --json
.\uvkeel.exe pack --request examples/agent/pack.json --json
.\uvkeel.exe check --request examples/agent/check.json --json
```

Expect `passed: true` on two triangles with 4 px padding. Files are under `examples/agent/out/`. To repeat, copy the [example inputs](examples/agent/) into a fresh directory without `out/`. See the [agent quick start](AGENTS.md#quick-start) for checking your own OBJ.

For source builds, use Rust 1.94.1 or newer and `cargo build --locked --release -p uvkeel`. Use the executable in `target/release`. Add its directory to PATH for commands written as `uvkeel`. Compare `release_tag` in discovery to identify a packaged beta. The CLI version, native ABI and job interface have independent versions.

## Inspect an existing texture

This job requires a development build that lists `overlay` under `operations`. From the root of a fresh source checkout after the build above, run

```sh
uvkeel overlay --request examples/agent/overlay/cyan.json --json
uvkeel overlay --request examples/agent/overlay/pink.json --json
```

Inspect the two `overlay.png` files under `examples/agent/out/overlay/`. Both trace the same panels on the [original fabric](examples/agent/overlay/fabric.png). No modeler, packing job or DLL is needed. See [line style and texture limits](docs/features/overlay.md) and the existing [filled packing diagram](docs/features/layout_svg.md).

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

A chart is one UV island. An atlas holds the packed islands in one texture. Check `operations` in `uvkeel describe --json` before using these jobs. Some require a source build.

| Goal | Job | Expected result |
| --- | --- | --- |
| Flatten a 3D mesh | [`unwrap`](docs/features/unwrap.md) | Local charts in corner order. Different charts may overlap. |
| Project a mesh or reuse its UVs | [`map`](docs/features/map.md) | Normalized UVs and chart IDs. Placement may still be needed. |
| Move existing charts | [`align`](docs/features/align.md) | [Orient and transform](docs/features/chart_transforms.md) selected islands without repacking. |
| Find a bad chart | [`quality`](docs/features/quality.md) | Flips, collapse and internal overlap. A matching mesh adds distortion. |
| Inspect a seam | [`shared`](docs/features/shared.md) | Matching vertices or edges by index, XYZ or UV. No writes. |
| Limit a later edit | [`select`](docs/features/select.md) | Saved vertices or edges. UVs stay in place. |
| Explain a fixed vertex | [`vertex_locks`](docs/features/vertex_locks.md) | Per-vertex locks for a planned relaxation. No writes. |
| Improve existing UVs | [`relax`](docs/features/relax.md) | Accepted edits and a before/after report. |
| Fit islands into a tile | [`pack`](docs/features/pack.md) | A 0–1 atlas with pixel margins. Each island keeps its shape. |
| Test the saved atlas | [`check`](docs/features/check.md) | Overlap, collapsed triangles, bounds and gap violations. |
| Inspect existing UVs on a texture | [`overlay`](docs/features/overlay.md) | A PNG copy with colored UV lines in the original placement. |
| Locate covered pixels | [`regions`](docs/features/regions.md) | Pixel spans, parts, materials, neighbors and chart transforms. |

[Revise a chart](docs/revisions.md) before packing. [Compare group layouts](docs/cli.md#group-packing) for rows, grain direction or fixed coordinates. [Reuse an atlas](docs/revisions.md#reuse-and-rebake) to limit movement and identify rebake areas.

For indexed geometry, see the [Rust seam example](examples/manual_seam.rs). The development CLI and [mapping library](docs/integration.md) support [trim placement](docs/features/trim.md) and [intentional stacking](docs/features/stack.md).

## Use the library

**Rust** — Point your project at the checkout. The package name is `uv-tools` and the crate is `uv_tools`.

```toml
[dependencies]
uv-tools = { path = "../uvkeel" }
glam = "0.30"
```

**C or C++ on Windows x64** — The ZIP includes `uv_tools.dll` and `uv_tools.dll.lib` at its root. To rebuild from source and test the ABI, open an x64 MSVC developer prompt at the repository root and run

```bat
cargo build --locked --release -p uv-tools
cl /nologo /Iinclude examples\validate.c target\release\uv_tools.dll.lib /Fotarget\release\validate.obj /Fetarget\release\validate.exe
target\release\validate.exe
```

Expect `UVKeel ABI 0x00010002, triangle check 0`. The [header](include/uv_tools.h) and [caller](examples/validate.c) use the existing `uv_tools.dll` ABI. Library hosts supply mesh buffers.

## Measurements

### Packing benchmarks

**Development `90b077b`.** UVKeel passed **12/12** clearance and shape checks. It used the most atlas area on three layouts and took **5.03–5.06 s**. UVPackmaster3 CUDA led on Artist with **66.26%** fill to UVKeel’s **65.95%**.

![Time and fill for five packing workflows on four layouts. xatlas with NumPy finished first on three layouts. Blender won on HighRoof. UVKeel led on fill on three layouts.](docs/benchmarks.svg)

Python **xatlas + NumPy** packed the first three layouts fastest, in 0.96–1.47 s including shape correction. Blender’s built-in **Pack Islands** was fastest on HighRoof at 0.66 s with 33.68% fill. UVKeel filled 65.42% there in 5.03 s.

\* One UVPackmaster3 CPU result on HighRoof missed the 4 px minimum. Time includes all three trials. Fill uses passing trials. UVKeel and UVPackmaster3 had a five-second search setting. Blender and xatlas ran to completion. [Methods and all trials](docs/measurements.md#development-repacking) · Windows x64, Ryzen 5 5600X, RTX 3070.

### Unwrapping

[The same 23,905 triangles](docs/measurements.md#development-unwrapping) took **79.5 ms** in UVKeel, **106.2 ms** in Blender Smart UV Project and **1,260.2 ms** in Python xatlas. Mean stretch was 1.0085, 1.1210 and 1.0392 respectively. Closer to 1 is better. UVKeel packs separately. The other two timings include placement.

## Limits

- One packing request targets a single rectangular atlas. Choose a separate policy for deliberately stacked or tiled UVs.
- Up to 500,000 triangles and 65,536 packing charts per request. Search budgets affect the solution and elapsed time.
- The CLI and DLL were checked on Windows x86-64 MSVC. Other targets are unverified.

[MIT license](LICENSE) · [Third-party notices](THIRD-PARTY-NOTICES.txt)
