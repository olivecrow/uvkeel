# UV measurements

## Current example

The [atlas example](../examples/atlas.rs) is a small reproducible correctness check. It uses 12 panels, a 512 × 512 target, 4 px of padding, a single worker and up to 24 attempts. Run `cargo run --release --locked --example atlas -- --plot` to see each triangle as a chart ID and three pixel positions. The figure on the front page uses a Windows x64 run of this example.

## Archived comparison · December 2026

The Rust engine in these runs was **0.1.0, ABI 2**. UVKeel's beta source package is `uv-tools 1.0.0`. The comparison describes earlier work. No baseline has been substituted with a timing from this release.

### Packing a fixed layout

| Input | Islands | Rust CPU fill | UVPackmaster3 CUDA fill | Median seconds, Rust / CUDA |
| --- | ---: | ---: | ---: | ---: |
| Sewing · artist | 377 | 68.08% | 66.50% | 5.07 / 5.64 |
| Sewing · Unity | 1,215 | 50.74% | **51.28%** | 5.07 / 6.12 |
| Sewing · Smart UV | 1,576 | 56.13% | 54.73% | 5.08 / 6.09 |
| HighRoof · planar | 7,273 | 64.83% | 62.25% | 5.04 / 11.27 |

The table covers the four original fixed inputs from two meshes. Each cell is the median of five sequential runs on Windows x64, Ryzen 5 5600X, RTX 3070 8 GB. Each engine could pre-align the islands and rotate in 90° steps. Mirroring was disabled. The five-second setting controlled search. Measured elapsed time includes the operation through return, excluding loading, preparation, saving, warm-up and external scoring.

The acceptance criterion was **4 px after storage** between islands and at the tile border on a 2048² atlas. The Rust packer used 12 workers and a 4 px setting. UVPackmaster3 3.4.4 used CUDA, precision 2000 and a 5 px setting to meet the same output criterion. The 4 px setting in that configuration did not reliably clear the threshold. All 40 results above passed the common check after Float32 conversion. A separate shape check accounted for rotation and common scale.

Settings matter. With **both inputs set to 5 px**, CUDA filled 66.50% of the 377-island tile and Rust filled 66.13%. Only the Rust result met the tighter measured 5 px criterion there.

### Unwrapping the sewing machine

| Automatic 66° setting | Islands | Area-weighted mean stretch | Median operation time |
| --- | ---: | ---: | ---: |
| Rust, 12 workers | 611 | 1.0086 | 154.2 ms |
| Blender 5.3.1 Smart UV | 1,332 | 1.1210 | 107.9 ms |

Each method ran five times. Stretch closer to 1 indicates less distortion in this measure. Smart UV's operator included its default layout step. Rust's time covers unwrapping only. With the five-second pack and remaining work, the historical Rust call took approximately 5.30 seconds. Use the comparison to understand chart count and distortion on this mesh.

The original project datasets and third-party tools are outside this distribution. For a new comparison, freeze the same triangles and island boundaries, record actual elapsed time and check the resulting UVs with the same tolerance. The [benchmark harness](../examples/uv_bench.rs) accepts local binary fixtures as described in the [integration guide](integration.md).
