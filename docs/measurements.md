# UV measurements

## Development repacking

20 December 2026 UTC · `90b077b` · Windows 11 x64, Ryzen 5 5600X, RTX 3070. UVKeel used the [Rust example](../examples/uv_bench.rs) built with locked release settings. UVPackmaster3 3.4.4 ran in Blender 5.3.1 with 12 CPU threads or CUDA. Both used a 2048² atlas, automatic pre-rotation, 90° turns and a five-second search setting. UVKeel used 12 workers, seed 37 and 4 px padding. UVPackmaster3 used precision 2000 and a 5 px input margin. The common test requires **4 px after Float32 storage** between islands and at the tile edge.

The earlier input binaries were unavailable. For each original layout we recovered the chart IDs and ordered Float32 corners of the archived .NET packer’s median-fill atlas from the study viewer. We kept scale, orientation and corner order. All engines received the same UVs. Blender used planar geometry for these fixed UV islands. Changes in starting orientation make this a new repacking test. Compare the engines within this table. The [original study](#packing-a-fixed-layout) used other coordinates.

| Input and islands | Packer | Three times in seconds | Median s | Passed | Median valid fill |
| --- | --- | ---: | ---: | ---: | ---: |
| Artist · 377 | UVKeel CPU | 5.073 / 5.055 / 5.062 | 5.06 | 3/3 | 65.95% |
| Artist · 377 | UVPackmaster3 CUDA | 5.575 / 5.702 / 5.712 | 5.70 | 3/3 | 66.26% |
| Artist · 377 | UVPackmaster3 CPU | 6.516 / 5.939 / 6.024 | 6.02 | 3/3 | 64.51% |
| Artist · 377 | Blender Pack Islands | 43.010 / 41.953 / 47.035 | 43.01 | 3/3 | 45.62% |
| Artist · 377 | xatlas + NumPy | 1.013 / 0.956 / 0.959 | 0.96 | 3/3 | 51.60% |
| Unity · 1,215 | UVKeel CPU | 5.110 / 5.026 / 5.020 | 5.03 | 3/3 | 52.16% |
| Unity · 1,215 | UVPackmaster3 CUDA | 6.026 / 5.997 / 5.803 | 6.00 | 3/3 | 51.69% |
| Unity · 1,215 | UVPackmaster3 CPU | 17.788 / 18.366 / 18.297 | 18.30 | 3/3 | 50.69% |
| Unity · 1,215 | Blender Pack Islands | 19.259 / 21.432 / 19.384 | 19.38 | 3/3 | 31.58% |
| Unity · 1,215 | xatlas + NumPy | 1.437 / 1.434 / 1.279 | 1.43 | 3/3 | 41.19% |
| Smart UV · 1,576 | UVKeel CPU | 5.035 / 5.033 / 5.035 | 5.03 | 3/3 | 55.55% |
| Smart UV · 1,576 | UVPackmaster3 CUDA | 5.984 / 6.288 / 5.990 | 5.99 | 3/3 | 53.76% |
| Smart UV · 1,576 | UVPackmaster3 CPU | 11.682 / 11.527 / 12.903 | 11.68 | 3/3 | 52.76% |
| Smart UV · 1,576 | Blender Pack Islands | 28.067 / 27.689 / 26.453 | 27.69 | 3/3 | 33.72% |
| Smart UV · 1,576 | xatlas + NumPy | 1.397 / 1.564 / 1.471 | 1.47 | 3/3 | 45.43% |
| HighRoof · 7,273 | UVKeel CPU | 5.069 / 5.029 / 5.033 | 5.03 | 3/3 | 65.42% |
| HighRoof · 7,273 | UVPackmaster3 CUDA | 13.261 / 37.542 / 38.839 | 37.54 | 3/3 | 62.24% |
| HighRoof · 7,273 | UVPackmaster3 CPU | 34.392 / 36.949 / 42.613 | 36.95 | 2/3 | 62.24% |
| HighRoof · 7,273 | Blender Pack Islands | 0.770 / 0.661 / 0.656 | 0.66 | 3/3 | 33.68% |
| HighRoof · 7,273 | xatlas + NumPy | 1.291 / 1.194 / 1.123 | 1.19 | 3/3 | 46.91% |

Time medians include failed validation attempts. UVKeel ran in a fresh process with input and binary output included. UVPackmaster3 timing covers its operator in a running Blender, including engine startup, excluding mesh creation and the test harness writing the result. The UVPackmaster3 session warmed up both devices. Device order alternated between rounds. UVKeel ran separately with rotating input order. This shared PC was not isolated. On HighRoof alone CUDA ranged from 13.26 to 38.84 s.

The same independent C# checker measured area, overlaps, gaps, border and collapsed triangles on all 60 scored outputs and 12 uncorrected xatlas layouts. Each island also had to match its input under a single global scale and per-island rotation and translation within 0.002 px. All UVKeel, CUDA, Blender and corrected xatlas results passed. On the third HighRoof CPU attempt UVPackmaster3 reached 61.51% with two short gaps and a minimum of 3.9968 px. The scored table excludes that fill. The binary SHA-256 was `88367bb6cdde9b5ebe407ce68c48cb395bfc175abd98c6a6607bf291a86e41a1` for UVKeel.

### Blender and Python packers

Blender 5.3.1 used built-in `bpy.ops.uv.pack_islands` in a factory session without add-ons. Use concave boundaries, cardinal rotations, scaling, no overlap merging and a fractional margin of 4.01/2048. The extra 0.01 px protects against rounding. Time the operator on a fresh mesh each trial. Both Blender and xatlas ran their own search to completion without a five-second budget.

Python 3.11.9 used xatlas 0.0.11 and NumPy 2.4.6. For each island, weld equal vertex IDs with identical UVs. Pass Float32 UVs in 2048-pixel units, UInt32 faces and a column of island IDs as face materials to `Atlas.add_uv_mesh`. Request resolution 2048 and padding 5 with both rotation flags off. Keep other defaults. The output dimensions were 3496 × 3459, 3913 × 3615, 3726 × 3694 and 3667 × 3666 in table order. Fit the longer axis into the square tile using the same scale on both axes. The timed interval includes atlas creation, packing, reading the result and the following NumPy adjustment. It excludes imports, input decoding and disk output.

1. Convert normalized output to pixels. On each axis subtract 0.5, multiply by `(2048 - 8.02) / (max(width, height) - 1)` and add 4.01.
2. Measure each island’s original and packed axis-aligned bounds. Use the smallest packed-to-original extent ratio across all islands and both axes as a common scale.
3. Place each original island at its packed box center with that scale. Save normalized Float32 corners in their original order.

The first step alone passed clearance in all 12 runs but failed the common-scale check in all 12. The table counts only the complete **xatlas + NumPy** workflow. During setup, normalized input also yielded only 4,586 groups on HighRoof. Pixel units recovered all 7,273. Neither setup trials nor uncorrected layouts count as additional scored runs.

## Development unwrapping

A new import of the sewing machine supplied identical positions and 23,905 ordered triangles to all three tools. Each ran once to warm up, then three times. The input contains the same Float32 coordinates and blank UVs. For the 66° comparison, set Smart UV Project to 66°, island margin 0.002, area weight 0 and aspect correction on. Use `uv_bench fresh.mesh 66 auto 4` with 12 workers. This measures an unwrap operation in memory, excluding packing on the Rust side. Smart UV Project includes its built-in layout. The ratio is the area-weighted mean of the larger UV stretch axis divided by the smaller one.

| Method | Warm-up ms | Three times in ms | Median ms | Islands | Mean ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| UVKeel | 82.586 | 77.726 / 99.876 / 79.545 | 79.545 | 609 | 1.008522 |
| Blender Smart UV | 103.682 | 106.249 / 147.512 / 101.468 | 106.249 | 1,332 | 1.121014 |
| Python xatlas, defaults | 1,265.934 | 1,260.185 / 1,239.714 / 1,270.942 | 1,260.185 | 1,169 | 1.039244 |

The UVKeel example verified positive Jacobians and no self-overlap within each chart. Blender had no flipped triangles. For xatlas, merge exact XYZ duplicates into 11,952 vertices before timing. Time `Atlas()`, `add_mesh`, default `generate()` and retrieval of the 1299 × 1292 layout. Check the corner mapping and calculate stretch in pixel space. The 550 mirrored islands contained 11,463 triangles. Each island had consistent winding internally. This default unwrap includes packing and uses its own seam choices. These checks do not establish a shared final packed clearance. The mesh input SHA-256 was `cf927d5b0d133dc6ad7436d021a523fb68b00abf1c765a4c592384c074607efd`. The source assets remain external to this package.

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

The table above uses the archived `packing.csv` rows for `rust_auto5`, `p2000m5_cuda_5s_auto` and `p2000m5_cpu_5s_auto`. Values use the median `wall_ms` converted to seconds and median `fill` in percent.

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
