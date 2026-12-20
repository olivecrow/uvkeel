# Edit charts before packing

Use the source CLI when discovery lists `chart_quality`, `selective_relax`, `layout_reuse` and `uv_regions`. All operations use [Keel v1 jobs](cli.md). Paths are relative to each job file. The worked example uses [a two-part panel](../examples/agent/revision/). See [measured shield and door runs](measurements.md#shield-lod0) for larger jobs.

## Run the example

From the source root, put the built executable on PATH. Use a fresh copy of the example directory for repeated writes. The example starts with two local charts that share UV space. Chart 7 has a misplaced center. Chart 91 is the control.

```sh
uvkeel quality --request examples/agent/revision/quality.json --json
```

Expect exit 3 and `problem_charts:[7]`. Its peak axis ratio is 1.69, above 1.5. The overlap with chart 91 is allowed. Continue after reading the verdict.

```sh
uvkeel relax   --request examples/agent/revision/relax.json --json
uvkeel quality --request examples/agent/revision/recheck.json --json
uvkeel pack    --request examples/agent/revision/pack.json --json
uvkeel check   --request examples/agent/revision/check.json --json
uvkeel quality --request examples/agent/revision/final-quality.json --json
uvkeel regions --request examples/agent/revision/regions.json --json
uvkeel pack    --request examples/agent/revision/reuse.json --json
```

![One center vertex moves on chart 7 before both charts are packed with a four-pixel gap.](figures/workflow.svg)

Four corner entries move from `[0.70,0.45]` to approximately `[0.50,0.50]`. The peak axis ratio falls to 1.00. All three audits after the edit should pass.

All four layout jobs repeat `padding_px:4` and `border_px:2`. The [sample pack](../examples/agent/revision/pack.json) caps the search at 12 attempts for a quick demo. For production, [set a fill goal and time budget](features/cpu.md) and check `result.fill_percent`.

The last command flags a geometry change on chart 91 with `changed_charts:[91]`. Its UVs stay in place, but it still needs a bake. Expect `moved_charts:0` and `affected_charts:1`. For real revisions, supply the revised charts and repeat both saved-coordinate checks.

For new UVs, [choose a method](cli.md#choose-a-mapping-method). Either command below starts a separate example. Use its returned file for `inputs.charts` and its own chart IDs in later jobs.

```sh
uvkeel unwrap --request examples/agent/revision/unwrap.json --json
uvkeel map --request examples/agent/revision/map.json --json
```

## Measure

`quality` is read-only. Supply local or normalized `inputs.charts`. Add `inputs.mesh` in metres for surface statistics. A mesh alone uses stored UVs. For a bare OBJ set `resolution_px` to the delivery size, especially for rectangular atlases. The default 1 × 1 assumes a square. Select handoff UVs with `source_channel`.

- Match three consecutive UV corners to each mesh face in its original winding. Check the triangle count, optional mesh `chart_ids` sidecar and handoff binding. For unbound files the producer must guarantee correspondence. Reorder before pairing if an exporter sorted faces. Pass the returned `mesh_revision` in later job parameters to detect changed geometry or order.
- Each chart gets a separate continuous overlap check. Shared edges are allowed. Bounds and distances between charts belong to `check`. Negative signed UV area indicates a flip. Compare `mirrored_charts` with `mixed_winding_charts` to distinguish uniformly negative islands from folds. Flipped faces still contribute distortion samples. A collapsed UV counts toward total 3D area only in the distortion percentages. If all UVs collapse, `axis_ratio` is null. Degenerate 3D geometry stops measurement.
- Inspect `summary`, `charts`, `parts` and `materials`. An OBJ group names the part, falling back to the object. `detail:"issues"` filters chart rows. `detail:"summary"` skips breakdowns. `max_examples` limits representative findings. IDs are zero-based, with UV and position centroids in input coordinates and metres.
- A violated limit, flip, collapse or internal overlap returns exit 3. A comparison budget failure returns `CHECK_INCOMPLETE` with no verdict. Without a mesh, surface fields are absent and surface thresholds are rejected.

| Field | Definition |
| --- | --- |
| `uv_area`, `area_px2`, `surface_m2` | Absolute triangle areas in file units, destination pixels when normalized, and square metres |
| `density`, `relative_density` | Square root of UV area divided by surface area, in pixels or local units per metre. Relative density divides the chart value by the whole mesh value. |
| `axis_ratio` | Largest divided by smallest local linear scale from the surface to UV. A value of 1 means equal scale in all directions. `max_axis_ratio` defaults to 1.5. |
| `stretch`, `compression` | Largest local scale divided by chart density, and chart density divided by smallest local scale. Values above 1 indicate stretching or compression. |
| `linear_distortion`, `area_distortion` | Larger linear factor, and larger of relative local area scale and its reciprocal. Set optional `max_linear_distortion` and `max_area_distortion` at or above 1. |
| `median`, `p90`, `p95`, `p99`, `max`, `worst` | 3D-area-weighted quantiles of valid samples and the maximum with a representative face |
| `over_percent`, `over_limit_percent` | Percentage of total 3D area strictly above one limit or any limit. Count each face once for the union. |

## Relax existing UVs

Supply `inputs.mesh` and optionally `inputs.charts` as above. Use `params.charts:[7]` for specific IDs, `"violations"` for charts above distortion limits or `"selection"` with a [saved vertex or edge selection](cli.md#vertex-and-edge-selection).

```json
{"interface_version":1,"request_id":"fix","inputs":{"mesh":"panel.obj","charts":"raw.json"},"params":{"charts":"violations","max_axis_ratio":1.4,"boundary":"fixed","soft_vertices":[0],"pinned_vertices":[1],"iterations":640,"stop_when_met":true,"max_seconds":2},"output_dir":"fix"}
```

| Control | What can move |
| --- | --- |
| `boundary` | `fixed` (default) holds the outline, `soft` resists movement, `free` allows it. Other locks still apply. |
| `fixed_boundary_charts` | Hold these outlines during `relax`. For an ID list or saved selection, every listed chart must be selected. With `charts:"violations"`, any existing chart ID is allowed. This does not pin atlas placement. |
| `soft_vertices` | Let specific boundary positions move against a spring, even in fixed mode. Higher `boundary_weight` resists more. Default 0.18. |
| `pinned_vertices` | Lock zero-based mesh position IDs across selected charts. Omit these IDs from `soft_vertices`. |
| `pinned_corners` | Lock one UV copy by [flat corner](cli.md#vertex-and-edge-selection), including every face using that copy. |
| `inputs.seams` | Lock both ends of explicit position pairs such as `[[0,4]]`. |
| `lock_material_boundaries` | Lock both sides by default. `false` removes only this lock. Continuous UVs stay connected. Split copies move independently, even when selected together. |

- `preserve_direction:true` removes overall chart rotation. Individual edges may turn. The solver restores chart area. `area_tolerance` limits relative change after rounding to 0.0001 (0.01%) by default.
- `iterations` caps nonlinear steps per chart, default 128. With `stop_when_met:true`, charts meeting limits are skipped. Budgets above 256 first try 128 steps, then spend the balance only on unresolved charts. `max_seconds` is shared solver time. Safety projections, validation and file I/O can extend elapsed time.

### Inspect vertex locks

Locks depend on the job. `vertex_locks` shows what would be fixed on the supplied UVs. For a new edit, query the required constraints and defaults first. For a retry, use the current UVs and previous `relax` settings. Omit `output_dir`. A query with a lock already disabled cannot show why it mattered.

**Check the faces that missed the target**

1. Run `quality` with the mesh and matching limits. Use `detail:"issues"` and read `result.charts`. For each chart with `axis_ratio.over_percent > 0`, take `t` from `axis_ratio.worst.triangle_id`. For another limit, use that metric's `worst`.
2. Collect `3*t`, `3*t+1` and `3*t+2` for each face in one `params.vertex_corners` list. These are global corner IDs. Match each in `result.vertices[].corners`. See the [PowerShell example](features/vertex_locks.md#collect-corners-in-powershell). `reason_counts` spans all matches and the first page may cover just one chart.
3. Review every lock on those vertices. A lock can restrict a face without explaining the entire error. If UVs may move along a material edge, compare the same query with `lock_material_boundaries:false`. Keep required pins, seams and outlines. More iterations cannot move a fixed vertex.

Run `uvkeel vertex_locks --request examples/agent/revision/worst-face.json --json`. The [quality example](../examples/agent/revision/quality.json) identifies triangle 1 on chart 7. Of corners `[3,4,5]`, 3 has two locks, 4 has one and 5 is free. The row for 5 starts at `corner:2`.

To check the entire chart, run `uvkeel vertex_locks --request examples/agent/revision/vertex-locks.json --json`.

On the [panel](../examples/agent/revision/vertex-locks.json), chart 7 has four fixed vertices and one free center. Mesh vertex 0 has a pin, a material edge and a fixed outline. Releasing one lock leaves two. Read every entry in `result.vertices[].reasons`.

| Reason | Why the UV vertex stays fixed |
| --- | --- |
| `pinned_vertex` | A source position index is in `pinned_vertices`. |
| `pinned_corner` | One of its face corners is in `pinned_corners`. |
| `outside_selection` | At least one corner of the solver vertex is outside the saved selection. |
| `explicit_seam` | It touches an edge in `inputs.seams`. |
| `material_boundary` | Adjacent faces use different materials and material locking is on. |
| `non_manifold_edge` | More than two faces share a UV edge in this chart. |
| `fixed_boundary` | The chart outline is fixed by `boundary`, the default. |
| `fixed_boundary_chart` | This chart is in `fixed_boundary_charts` and the vertex is on its outline. |

**Choose the scope**

- Omit `charts` to inspect all charts. An ID list restricts the scope. Only `charts:"violations"` runs a distortion audit to choose charts.
- Use `charts:"selection"` with `inputs.selection` for selected vertices or edge endpoints. Set `include_unselected:true` to see the rest of the touched charts. Compare this unfiltered view with the counts in `relax.json` for charts the solver processed.
- Add `vertices:[0]` for every copy of position 0 in scope or `vertex_corners:[10]` for one UV copy. Both lists use zero-based indices. Their union also finds unselected vertices within the touched charts. Filters only change the report.

**Read one row**

- `corner` is the first flat corner. `corners` lists every occurrence. Within one chart, equal UVs with the same weld group form one solver vertex. Without weld groups the position index takes its place. `vertex_ids` lists all source indices. A partially selected weld can have `selected:true` and `outside_selection` together.
- `fixed` has one or more hard locks. `soft` can move against a spring. `free` has no vertex lock. Movable vertices may stay in place when a chart is skipped or the solver rejects a change.
- `reason_counts` counts each vertex once per reason across all pages. `limit` defaults to 128 rows per page, with a maximum of 16384. Pass `result.next_offset` as `params.offset` until null. Repeat the same job with `mesh_revision` and `uv_revision` to detect stale pages.
- To verify fixed outlines, set `charts` and `fixed_boundary_charts` to the same protected IDs. For each `boundary:true` row, compare all `corners` in the input and edited files **before packing**. [Absolute atlas pins](features/pinned_charts.md) are separate.

To edit, return to the original `relax` request. Leave `vertices`, `vertex_corners`, `include_unselected`, `uv_revision`, `offset` and `limit` on the query only.

### If relaxation stalls

`before` and `after` cover **only the selected charts**. Run `quality` on the entire saved file with the same mesh and limits. In `relax.json`, `reason` and `fixed_vertices` describe each chart. Use [`vertex_locks`](#inspect-vertex-locks) on the original edit input to explain individual locks.

From the package root in PowerShell 7, inspect the example edit before raising iterations.

```powershell
$edit = Get-Content -Raw examples/agent/out/revision/edit/relax.json | ConvertFrom-Json
$edit.charts | Select-Object chart_id, reason, fixed_vertices, iterations
```

| Result | Next step |
| --- | --- |
| `improved` | Compare the new peak with the limit. An accepted edit can still miss the target. |
| `all_fixed` | Check `vertex_locks` for every active reason. More iterations cannot move a locked vertex. |
| `axis_guard`, `linear_guard` or `area_guard` | The candidate raised that peak. The chart kept its input UVs. Check constraints before retrying. |
| `time_limit` | Review `time_limit_reached` and the unfinished charts before increasing the solver budget. |

If the brief allows UV motion along material edges, `lock_material_boundaries:false` keeps material assignments and UV splits intact. `boundary:"free"` alone leaves the material lock active. Keep required pins and explicit seams. Retry on the last accepted UVs within the original edit scope. Use `charts:"violations"` only when all violating charts are eligible.

Acceptance requires a lower area-weighted conformal and log-area error, no increase in peak axis, linear or area distortion, and no increase in surface share over each limit or their union. No new collapse, flip or self-overlap is accepted. Uniformly negative charts retain their winding. Mixed winding stays unchanged. Normalized edits also roll back charts involved in new overlap pairs and recheck the combined atlas. Local charts stay independent. For normalized UVs from an unplaced projection such as `map`, set `independent_charts:true` to allow intersections between separate charts before packing. Use `check` separately for final bounds and padding.

## Reuse and rebake

Keep chart IDs, corner order, resolution, channel and rules stable. In a chart file, `chart_ids[t]` names the island for the three `[u,v]` pairs starting at `corners[3*t]`.

| Job | `inputs.charts` | Other UV inputs |
| --- | --- | --- |
| `pack` with history | Revised pack input | `previous_charts` = old atlas, `previous_reference` = old pack input |
| `check` and `regions` for the new layout | New atlas | `reference_charts` = revised pack input |
| `regions` for the old mask | Old atlas | `reference_charts` = old pack input |

If editing the packed coordinates directly, omit `previous_reference`. Pass the matching mesh to `regions` for each revision. Reuse the same groups in `pack` and `check`.

- `reuse:"stable"` is the default with history. It tries previous similarities first, then searches free space around unchanged charts at the old common density. Early contour searches favor low mean squared corner displacement, including rotation. A later search may accept more movement to keep the fixed charts. The same group and Float32 audits apply. A failed search returns `FULL_REPACK_REQUIRED` with a reason and no output. A budget-limited failure cannot prove infeasibility.
- `reuse:"occupancy"` permits a full search. It keeps the stable solution if its verified fill is at least as good. Explicit pins always apply. Review `reuse` and `reuse_reason`.
- UV changes are detected by chart. Add `changed_charts` for geometry, material or shading edits with unchanged UVs. `changes.json` lists old and new boxes, matched corner displacement in pixels, and conservative UV rectangles expanded by the requested padding. The existing `clear_px` and `rebake_px` fields describe affected areas. Downstream tools decide whether any update is needed. Added, removed or resized charts can lack a matched displacement. Match corners in the same order within each ID. Use masks when boxes contain other charts. Evaluate occlusion, filtering and other cross-chart dependencies separately.

## Export regions

Use the saved atlas, its matching mesh and its exact pre-pack UVs. For `regions`, copy **only the two margins** from the placement settings. See [check.json](../examples/agent/revision/check.json) and [regions.json](../examples/agent/revision/regions.json).

| From `check` | In `regions` |
| --- | --- |
| `padding_px` and `border_px` | Repeat both. For example, `{"padding_px":12,"border_px":6}`. Omitting the border would require 12 px at the edge. |
| `resolution_px` | Omit. The saved atlas supplies the size. Sending it returns `UNKNOWN_FIELD`. |
| `groups` and `rotation` | Omit. `check` verifies placement rules. `regions` rechecks geometry and margins. |

`regions.json` links mesh, source UV and packing revisions to chart IDs, part/material triangle ranges and directed boundary segments. Look up each `chart_id` by value, never by array offset. If export reordered faces, apply the same permutation to both chart files and refresh the revision IDs before using triangle ranges. A handoff also identifies `source_part_id` and `source_variant`. Coordinates start at the lower left. Range ends are exclusive.

![A triangle covers 24 texel centers in an 8 by 6 box. The highlighted run covers columns 1 to 5 on row 3.](figures/coverage.svg)

For this triangular crop, `bbox_px:[1,1,9,7]` encloses 48 pixels. Only 24 centers are inside the chart. The span `[3,1,6]` includes x = 1 through 5 on row 3.

- `bbox_px` is `[x0,y0,x1,y1]`. Use `runs_px` spans `[y,x0,x1]` for the actual mask. Holes remain empty. `valid_texels` is the count of covered centers. `bbox_coverage` and `atlas_fraction` divide it by the box and atlas pixel counts. Pack fill uses continuous triangle area.
- `neighbors` lists charts sharing mesh edges. `texel_neighbors` uses a Chebyshev gap in empty cells up to `neighbor_px` (default rounded-up padding, capped at 256).
- `major_axis_px` is an unsigned area principal axis or null for symmetric charts. `u_direction_px` and `rotation_deg` describe the packed source U axis. For normalized source UVs, multiply by the source resolution first. Compute `output_px = output_origin_px + matrix × (input − input_origin)`. Use the saved corners for exact Float32 values.

UVKeel reports UV placement and coverage. For a visual review, [draw the saved edges](features/overlay.md) on a copy of the matching PNG. Keep mesh edits, baking and production texture changes in their respective tools. WorldYard can guide this workflow independently.
