# UV measurements

## Editing before packing · December 2026

Windows x64, local optimized source build. See the [job sequence and metric definitions](revisions.md). The production meshes are external. The small [panel jobs](../examples/agent/revision/) exercise the same interfaces.

### Shield LOD0

The four saved runs each have 47 charts and a 4096 × 4096 atlas with a 12 px gutter and border. The exporter sorted faces. Match each ordered triple of printed UVs in the saved OBJ uniquely to its original packed triple at ten decimal places, then verify the chart ID before pairing 3D corners with local UVs. All faces matched. Each row below used `quality` without calling `pack`. Fill comes from the saved atlas.

| Revision | Triangles | Local maximum axis ratio | Surface above 1.5 | Charts above 1.5 | Saved fill |
| --- | ---: | ---: | ---: | ---: | ---: |
| layoutA | 120,272 | 5.84745 | 5.272947% | 25 | 79.7830% |
| layoutB | 120,272 | 2.13862 | 0.011083% | 7 | 78.8184% |
| fitted | 120,008 | 1.72240 | 0.002920% | 7 | 79.0179% |
| Atlas | 120,008 | 1.34748 | 0% | 0 | 77.7379% |

All four saved layouts passed `check`. Each surface share matched the original JavaScript measurement to within 0.000001 percentage points. A separate local edit at a 1.5 limit brought layoutA below the limit. On layoutB and fitted, four and five charts still exceeded it. Inspect the per-chart acceptance reasons and remeasure after mesh changes.

For the solver comparison, regenerate the **final** geometry and capture UVs before the existing `relax(64)` call. That call reproduced the archived Atlas input byte for byte. The common starting UVs had 4.32934% of surface above 1.5. The JavaScript solver took 1.066 s in process. UVKeel's relaxation job includes input, selection, before/after audits and output.

| Same final geometry | Maximum axis | Maximum linear | Maximum area | Fill | Minimum gutter |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before relaxation | 3.19021 | 3.00654 | 2.95932 | — | — |
| JavaScript, saved Atlas | 1.34747 | 1.74611 | 2.30056 | 77.737944% | 12.00806 px |
| UVKeel, saved atlas | 1.32524 | 1.61396 | 2.09206 | 77.737941% | 12.00803 px |

Use `charts:"violations"`, `max_axis_ratio:1.4`, `max_area_distortion:2.25`, `iterations:640`, `stop_when_met:true`, `boundary:"soft"` and `boundary_weight:0.01`. Fix the front and lining outlines with `fixed_boundary_charts:[0,5,6]`. The comparison releases the material lock with `lock_material_boundaries:false`. Continuous UVs stay connected. Split copies move independently. These are job settings.

A control run kept the default material lock. All 30,418 UV corner references on 4,884 material edges stayed fixed before packing. Its saved atlas met the 12 px margins and filled 77.73794%. It still had 0.29534% of surface above 1.5, with peak 2.05874. Of the 14 affected charts, four fell below the limit on another local pass. The following timings use the movable shared edges.

- 25 edited charts covered 119,504 faces. 23 finished in 128 steps and two used 640. Of 360,024 corners, 356,526 changed. All 1,512 corners on the other 22 charts matched exactly. Maximum relative chart area change was below 2 × 10⁻¹⁴.
- With four workers, seed 119, automatic rotation, `target_percent:77.73` and `max_seconds:12`, the six CLI calls took 4.63–5.64 s across three runs, median 4.72 s. Median local quality → relax → quality took 1.97 s with zero packs. Median pack time was 2.32 s. The total includes one pack, `check` and saved `quality`. Exporting `regions` took a separate 0.35–0.49 s. All three atlas files matched byte for byte.
- The original 82% target and 40 s search budget took 42.55 s total on the final build, including 40.11 s in `pack`. This run reached 78.15667% with maximum axis ratio 1.32524 and minimum gutter 12.00806 px. Time-limited searches can vary. The historical 8 min 41 s included geometry revisions. These CLI timings start at existing UVs, include process startup and file I/O, and exclude mesh generation, OBJ conversion and independent audits.
- The saved OBJ passed with and without its chart sidecar. No flips, collapses, overlaps, margin or layout violations were found. Bisection of the continuous margin check located the minimum gutter within 0.000031 px. The smallest border was 12.004 px. An independent triangle raster matched all 13,038,628 covered pixel centers. The maximum transform residual was 0.00018 px. Restoring the OBJ face order for both atlas variants preserved every pixel span and mapped all 120,008 triangles to the correct part and material.

### Shared vertices and edges

On the saved LOD0 OBJ and its chart ID sidecar, an independent scan grouped all 360,024 face corners by source index or unordered source edge. Subdivide each group by chart ID and corresponding texture indices. Compare `shared` and `select` against the resulting handles, incident faces, endpoint order, UVs, parts and materials. The 60,018 mesh positions were all distinct. Both `mesh` and `position_3d` returned the same groups.

| Source | Unique mesh elements | Multiple UV copies | Across charts | Split only within one chart |
| --- | ---: | ---: | ---: | ---: |
| Vertex | 60,018 | 1,670 | 1,540 | 130 |
| Edge | 180,012 | 1,702 | 1,566 | 136 |

Starting with one corner per split, `include_shared:true` expanded 1,670 UV vertices to 3,404 and 1,702 UV edges to 3,404. Each set covered 10,473 endpoint corners. Of the cross-chart edges, 416 crossed materials. Edge `[10688,10689]` in chart 0 matched the reversed side in chart 7. Relaxing this selection with default locks changed zero corners. These checks needed zero packs.

The [duplicate-index fixture](../examples/agent/selection/duplicates.obj) separately tests coincident XYZ, signed zero, a near miss, a reversed edge and an unrelated UV stack. [Run the jobs](cli.md#vertex-and-edge-selection).

### Vertex locks on the saved shield

An independent OBJ scan compared all 61,752 relaxation vertices and 360,024 corner references with [`vertex_locks`](features/vertex_locks.md). The 47 charts retained their authored IDs. Every vertex matched its UV, corner list, boundary state and reasons under each boundary policy.

| `boundary` | Fixed | Soft | Free |
| --- | ---: | ---: | ---: |
| `fixed` | 7,856 | 0 | 53,896 |
| `soft` | 5,330 | 2,526 | 53,896 |
| `free` | 5,330 | 0 | 56,422 |

The 3,404 outline vertices and 5,330 material-edge vertices shared 878 members. With free outlines, all 47 fixed counts matched `relax`. The selected BrightSteel and CrimsonVelvet edge in charts 1 and 5 had four UV endpoints across 15 corners. Each reported `material_boundary`. A read-only query with that lock disabled returned four free endpoints. The locked edit changed zero corners. No packing was needed.

A separate pre-pack edit selected the 25 charts above the 1.5 axis limit. It fixed the outlines of charts 0, 5 and 6 and kept material locks on. Of 358,512 selected corner references, 30,536 were locked. All stayed put while 321,904 other corners moved. No unselected corner moved. Two charts rejected the edit under `axis_guard`. The edited UVs and `relax.json` matched the previous build byte for byte.

### Revisions and directional wood

Substitute one edited shield chart at a time into the archived input. Use `reuse:"stable"` at the previous density. IDs 1, 7 and 29 kept their previous transforms. IDs 11 and 33 moved to verified free space. Pack jobs took 0.304–0.560 s each by CLI elapsed time. Each test kept all other 46 charts identical. Peak matched-corner displacement was 17.8 px for chart 11 and 3,198.9 px for chart 33, which landed in a distant slot. Read the old and new rectangles in `changes.json` before deciding which texels to rebake.

The door regression used 35,156 triangles and 1,414 charts at 4096², 12 px padding, 6 px border, seed 37, one worker and 20 attempts. The ordered and pinned wood layouts reached 68.3746% and 68.2321% fill. Neither rotated any of the 198 wood charts. The CLI reported 1.348 s and 2.266 s for packing, with minimum gaps of 12.0078 px and 12.0000 px. Both passed the layout and margin checks. An unchanged revision moved no charts. Resizing one iron chart kept all 1,413 others fixed in 0.126 s and 0.141 s respectively.

The door also tests distinct mesh indices at identical XYZ. Its 29,040 positions have 18,684 unique coordinates. In both layouts, an independent scan found 1,056 split position groups and 1,188 split edge groups touching wood. Each lookup expanded to 2,376 UV elements. `shared` and `select` agreed on every handle. Both stored layouts still passed `check` with zero rotation and padding violations.

Strict door `quality` still flags the input's 551 uniformly mirrored charts (14,370 faces) and 4.53122% of surface above 1.5. No triangle changed sign and no chart mixed signs in either layout.

## Current example

The [atlas example](../examples/atlas.rs) is a small reproducible correctness check. It uses 12 panels, a 512 × 512 target, 4 px of padding, a single worker and up to 24 attempts. Run `cargo run --release --locked --example atlas -- --plot` to see each triangle as a chart ID and three pixel positions. The figure on the front page uses a Windows x64 run of this example.

## Archived comparison · December 2026

The Rust engine in these runs was **0.1.0, ABI 2**. UVKeel's beta source package is `uv-tools 1.0.0`. The comparison describes earlier work. No baseline has been substituted with a timing from this release.

### Packing a fixed layout

| Input | Islands | Rust CPU fill | UVPackmaster3 CUDA fill | UVPackmaster3 CPU fill | Median seconds, Rust / CUDA / UVPackmaster3 CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| Sewing · artist | 377 | 68.08% | 66.50% | 64.50% | 5.07 / 5.64 / 5.84 |
| Sewing · Unity | 1,215 | 50.74% | **51.28%** | 50.11% | 5.07 / 6.12 / 20.79 |
| Sewing · Smart UV | 1,576 | 56.13% | 54.73% | 54.73% | 5.08 / 6.09 / 18.45 |
| HighRoof · planar | 7,273 | 64.83% | 62.25% | 62.25% | 5.04 / 11.27 / 33.59 |

The [README chart](../README.md#packing-benchmarks) uses the archived `packing.csv` rows for `rust_auto5`, `p2000m5_cuda_5s_auto` and `p2000m5_cpu_5s_auto`. Values use the median `wall_ms` converted to seconds and median `fill` in percent.

The table covers the four original fixed inputs from two meshes. Each cell is the median of five sequential runs on Windows x64, Ryzen 5 5600X, RTX 3070 8 GB. Each engine could pre-align the islands and rotate in 90° steps. Mirroring was disabled. The five-second setting controlled search. Measured elapsed time includes the operation through return, excluding loading, preparation, saving, warm-up and external scoring.

The acceptance criterion was **4 px after storage** between islands and at the tile border on a 2048² atlas. The Rust packer used 12 workers and a 4 px setting. UVPackmaster3 3.4.4 used both CPU and CUDA, precision 2000 and a 5 px setting to meet the same output criterion. The 4 px setting in that configuration did not reliably clear the threshold. All 60 results above passed the common check after Float32 conversion. A separate shape check accounted for rotation and common scale.

Settings matter. With **both inputs set to 5 px**, CUDA filled 66.50% of the 377-island tile and Rust filled 66.13%. Only the Rust result met the tighter measured 5 px criterion there.

### Unwrapping the sewing machine

| Automatic 66° setting | Islands | Area-weighted mean stretch | Median operation time |
| --- | ---: | ---: | ---: |
| Rust, 12 workers | 611 | 1.0086 | 154.2 ms |
| Blender 5.3.1 Smart UV | 1,332 | 1.1210 | 107.9 ms |

Each method ran five times. Stretch closer to 1 indicates less distortion in this measure. Smart UV's operator included its default layout step. Rust's time covers unwrapping only. With the five-second pack and remaining work, the historical Rust call took approximately 5.30 seconds. Use the comparison to understand chart count and distortion on this mesh.

The original project datasets and third-party tools are outside this distribution. For a new comparison, freeze the same triangles and island boundaries, record actual elapsed time and check the resulting UVs with the same tolerance. The [benchmark harness](../examples/uv_bench.rs) accepts local binary fixtures as described in the [integration guide](integration.md).
