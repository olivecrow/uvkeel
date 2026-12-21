# UVKeel JSON jobs

[Quick start](../AGENTS.md#quick-start) · [Two-island files](../examples/agent/) · [Library calls](integration.md)

Run `uvkeel <op> --request job.json --json`. Substitute `-` for stdin and close it after one UTF-8 document. Paths start at the job file, or the working directory for stdin. A nested file owns its own paths. Use `uvkeel describe <op> --schema --json` for defaults, units and limits. Send geometry in files.

| Operation | Input | Output |
| --- | --- | --- |
| `unwrap` | `inputs.mesh`, optional `params.mode` and `hard_angle_deg` | Local charts in original corner order |
| `map` | `inputs.mesh`, optional `inputs.seams` and `params.mapping` | Normalized UVs, chart IDs and weld groups. [Choose a method](#choose-a-mapping-method). |
| [`align`](features/align.md) | Saved charts, optional mesh and pack constraints | Transformed charts with original IDs, order, welds and revision comparison |
| `quality` | Charts, mesh with UVs, or both in matching corner order | Flips, collapsed faces and overlap per chart. A mesh adds distortion. |
| `shared` | Mesh with UVs or paired charts and a vertex or edge list | Read-only [matching elements](#vertex-and-edge-selection) and incident faces |
| `select` | Same seeds, optional `include_shared` | `selection.json` or a read-only preview |
| `vertex_locks` | Same mesh, UVs and constraints as `relax`. Omit `output_dir`. | Read-only [states and lock reasons](revisions.md#inspect-vertex-locks) by UV vertex |
| `relax` | Mesh and selected charts, violations or saved elements | Existing chart IDs, revised corners and `relax.json` |
| `pack` | Charts, optional groups and previous atlas | Normalized Float32 coordinates, fill and optional `changes.json` |
| `regions` | Mesh, saved atlas and pre-pack charts. Size comes from the atlas. | `regions.json` with covered pixels, surfaces, neighbors and transforms |
| [`overlay`](features/overlay.md) | PNG texture and normalized charts or a mesh with UVs | Native-size `overlay.png` and manifest. No UV edits or verdict. |
| `check` | One of `inputs.mesh` or `inputs.charts` | Overlap, collapse, bounds and spacing across the saved atlas |

[Run the revision example](revisions.md) to see both read-only audits. Use `quality` before packing and after rounding. It allows separate charts to overlap. Use `check` on the saved atlas for spacing and bounds. A flipped triangle inside the tile can pass `check` and fail `quality`.

Use a fresh `output_dir` for each writing job. Read the relative paths in `artifacts`. Each declared file appears as a compact kind and path pair, including layout.svg and changes.json when requested. The manifest lists bytes and full diagnostics. Every write includes `keel_result.json`. UV-producing jobs also include `charts.json`. A null `passed` means no verdict. For an audit, require `passed:true`. Exit 3 with `ok:true` means violations were found. `CHECK_INCOMPLETE` exits 1 with no verdict. Inspect the manifest before retrying an interrupted write.

## Send a job from PowerShell

In PowerShell 7 at the package root, build the job as an object. This example reads one JSON document from stdin. The sample has a distortion violation, so expect exit 3 and chart 7.

```powershell
$job = @{
    interface_version = 1
    request_id = 'panel'
    inputs = @{
        mesh = 'examples/agent/revision/panel.obj'
        charts = 'examples/agent/revision/raw.json'
    }
    params = @{ max_axis_ratio = 1.5 }
}
$reply = $job | ConvertTo-Json -Depth 12 | .\uvkeel.exe quality --request - --json
$LASTEXITCODE
($reply | ConvertFrom-Json).result.problem_charts
```

For `work/job.json`, `output_dir:"edit"` writes to `work/edit`. For stdin, `edit` starts in the working directory. To make a restricted destination explicit from the package root, set `$job.output_dir = Join-Path $PWD "work/edit"` on a writing job before serialization. Use a new folder each time.

## Input files

- **OBJ** — Use triangles, positions in metres and consistent face UV indices when UVs are present. A bare OBJ exposes `uv0`. For padding, sharing a position edge and both texture indices joins two faces. To override ambiguous islands, supply `inputs.chart_ids` as a file of one nonnegative integer per triangle. `inputs.seams` for mapping and relaxation is a file such as `[[0,2]]` using zero-based position indices.
- **Charts** — In [two.json](../examples/agent/two.json), `chart_ids[t]` identifies the island of triangle `t`. `corners[3*t+k]` holds its `[u,v]` pair for corner `k` (0–2). To compare revisions in matching order, group changed pairs at index `i` by `chart_ids[floor(i/3)]`. Normalized files add `uv_channel` and `resolution_px` as `[width,height]`. Packing normalized inputs restores pixel proportions before fitting. Preserve any `source` reference.
- **UV handoff v1** — Use `uv_handoff_export.json` as `inputs.mesh`. Keep its companion files together. Verify the actual OBJ channel with `params.uv_channel` on `check` or `overlay`, or `params.source_channel` on `map` and `unwrap`. For `quality`, `shared`, `select`, `relax` and `regions`, `params.source_channel` selects the handoff channel. On `map` and `pack`, `params.uv_channel` names the output. Bound outputs also include `uv_attachment.json` for the original part and variant. Keep the original handoff available while processing its charts.

For `pack`, `check` and `regions`, [carry both pixel margins forward](features/border_px.md). Only `pack` defaults to 4 px between charts. `check` and `regions` default to 0. Each job defaults the border to its own padding. In `regions`, omit `resolution_px`, `groups` and `rotation`. The saved file supplies its size.

Triangle IDs start at zero. `truncated:true` and `diagnostics_total` describe a sample of diagnostics. Counts still cover the completed audit. An incomplete audit has no verdict.

## Inspect a texture

Use [overlay](features/overlay.md) directly on existing coordinates. Supply `inputs.texture` and one of `inputs.charts` or `inputs.mesh`. The PNG determines the dimensions. For normalized charts its dimensions must match `resolution_px`. A mesh can use `inputs.chart_ids`. Omit packing controls and audit margins. Use `params.uv_channel` for a specific channel.

```sh
uvkeel overlay --request examples/agent/overlay/cyan.json --json
uvkeel overlay --request examples/agent/overlay/pink.json --json
```

Compare the [two requests](../examples/agent/overlay/). Only `line_color`, the output path and the request ID differ. Check identical `result.uv_revision` and `covered_pixels`. The [filled group layout](features/layout_svg.md) remains an optional output of `pack`.

## Choose a mapping method

Choose the coordinate system first. Check `space` in `charts.json` even when `quality` passes. Both commands preserve corner order and skip atlas placement.

| Desired output | Job and parameter | `space` |
| --- | --- | --- |
| Independent local coordinates per connected flat patch | [`unwrap`](../examples/agent/revision/unwrap.json) with `mode:"planar"` | `local` |
| A normalized projection per flat patch | `map` with `mapping:"faces"` | `normalized` |
| One normalized projection for the whole mesh | [`map`](../examples/agent/revision/map.json) with `mapping:"plane"` | `normalized` |

Every `map` method writes normalized coordinates and weld groups. UVs can lie outside 0–1. Choose `params.mapping` below. `pixels_per_metre` sets the starting density for new projections. Packing can rescale it.

| `mapping` | Result |
| --- | --- |
| `unwrap` (default) | Unfold the mesh with the cut policy below. `align_world_up:true` orients charts toward world up. |
| `plane` | Project all faces onto the same `u_axis` and `v_axis` frame, XY by default. Edge-on triangles can collapse. |
| `faces` | Project each connected coplanar patch in its own frame. |
| `box` | Project from box sides. Faces assigned to different sides form separate charts. |
| `cylindrical` | Wrap the sides by angle and height. Project the caps separately. |
| `spherical` | Use longitude and latitude. Both curved projections use `axis` and `seam_direction`. |
| `strip` | Straighten a recoverable quad strip. Other topology can return `STRIP_REJECTED`. |
| `edit` | Start from stored mesh UVs and rebuild chart and weld IDs. Use `relax` to reduce distortion. |

For `unwrap` and `map` with `mapping:"unwrap"`, `params.mode` controls cuts. `auto` uses `hard_angle_deg` (65° by default), `seams` requires stored UVs and follows their boundaries, `planar` projects connected flat patches and `manual` skips angle cuts.

On the [flat XY panel](../examples/agent/revision/panel.obj), `mapping:"plane"` with `v_axis:[0,0,1]` projects onto XZ and collapses all five triangles. `unwrap` with `mode:"planar"` keeps all five intact.

`map` reports `self_overlaps` as the number of charts that failed its internal check, including collapsed faces. Run `quality` for the number of overlapping triangle pairs (`overlaps`) and separate collapse and flip counts.

In `map`, pass explicit position pairs in `inputs.seams`. Set `keep_index_seams` for split indices, `split_materials` for material boundaries or `use_input_uv_seams` for stored UV breaks outside manual mode. These flags default to false. The separate `unwrap` job keeps index and material splits by default.

## Edit whole charts

Use [map](features/map.md) with `mapping:"edit"` to start from mesh UVs, or [align](features/align.md) to work directly from saved charts. Both use the same [orientation and transform order](features/chart_transforms.md), [trim](features/trim.md) and [stack matcher](features/stack.md). An existing chart ID list suffices for whole-island work. For example, pass `{"charts":[7],"offset_px":[4,0]}` as params on normalized charts. No element lookup or lock report is required. Unbound OBJ correspondence relies on the caller's original face order. For a saved revision use `params.uv_revision` and, with a mesh, `params.mesh_revision` to catch stale inputs.

## Vertex and edge selection

Use `inputs.mesh` with stored UVs, or add `inputs.charts` in matching corner order. Choose one seed list. Mesh and corner indices start at zero.

**Keep production IDs.** For a bare OBJ, UVKeel infers islands. If the author supplied one ID per triangle, pass its file path in `inputs.chart_ids` from the first query. In [the edge example](../examples/agent/selection/shared-edge.json), [islands.json](../examples/agent/selection/islands.json) names the two sides 17 and 42. Keep that file and `resolution_px` identical when saving or applying a selection. Use `params.source_channel` for a handoff.

| Seed in `params` | Meaning |
| --- | --- |
| `{"vertices":[0]}` | Source position index, e.g. the first OBJ `v` |
| `{"edges":[[0,1]]}` | Mesh edge between two position indices, in either order |
| `{"vertex_corners":[2]}` | One UV vertex at flat corner `3 * triangle_id + local_corner` |
| `{"edge_corners":[2]}` | Outgoing edge from local corner 2 to 0 of the same triangle |

Chart, source index, exact UV and optional weld group identify a UV vertex. The returned `corner` is the first occurrence of a vertex or outgoing edge across its incident faces. Different elements can have identical coordinates. Use `chart_id` to scope the seeds. Matches can cross charts, parts and materials. For a split within one chart, pick a flat corner.

1. Run `shared` to read the seeds and their matches. It writes nothing. A mesh index addresses all its UV copies in scope.
2. Run `select` with the same seeds. The default `include_shared:false` requires one UV copy per seed. Resolve `INVALID_SELECTION` with `chart_id` or a returned `corner`. Use `include_shared:true` to include all matches, or list chosen corners explicitly. For a preview, set top-level `dry_run:true` and omit `output_dir`.
3. A saved selection lists the chosen elements in `element_corners` and all occurrences of their vertices or endpoints in `corners`. Give `selection.json` to [`vertex_locks`](features/vertex_locks.md) and `relax` as `inputs.selection` with `params.charts:"selection"`. Keep the mesh, UVs, sidecar and resolution identical. Select again after a revision. Existing pins, seam locks and boundary rules take priority. Each chart is solved independently. Check `changed_corners` and remeasure.

| `match_by` | Compare both edge endpoints in either order |
| --- | --- |
| `position_3d` (default) | Exact XYZ, even across different position indices |
| `mesh` | Source position indices only |
| `position_uv` | Exact UV values, including stacks on unrelated geometry |

Signed zeros compare equal. A vertex needs one exact match. An edge needs both endpoints. Selection leaves topology and UV coordinates intact.

![The same edge at corner 0 matches corner 6 in 3D and corner 12 in UV space.](figures/matching.svg)

In [duplicates.obj](../examples/agent/selection/duplicates.obj), arrow labels are outgoing corner IDs. For `edge_corners:[0]`, `mesh` returns only 0. XYZ also finds reversed corner 6. UV also finds corner 12 on an unrelated surface.

- From OBJ positions 5 and 6, subtract one to get `edges:[[4,5]]`. Read `corner:6` on the Return side. Use `edge_corners:[6]` to select just that side. Add `include_shared:true` for both XYZ matches.
- OBJ position 6 alone uses `vertices:[5]`. Its exact XYZ matches include a vertex on Near. The edge on Near misses by 0.00000001 m at its other end.

- Group `elements` by `reference_corner`. `seed` marks the requested copies. `same_mesh` compares source indices. `reversed` compares edge direction in the chosen space. It is null for coincident endpoints.
- Each vertex gives `vertex_id`, `vertex_corner`, `position_m`, `uv` and, for a bare OBJ, `obj_vt`. `incidents` lists triangles, corners, parts and materials. Incident directions use the first face as the reference.
- `shared_groups` counts groups with multiple UV elements. `cross_chart_groups` and `different_index_groups` count subsets.

Counts cover the full selection. Pass `next_offset` as `offset` until null. `limit` defaults to 128. Pass `mesh_revision` and `uv_revision` back as parameters to reject stale pages or selections.

From the source root, run the [sample jobs](../examples/agent/selection/) with fresh output folders.

```sh
uvkeel shared --request examples/agent/selection/shared-vertex.json --json
uvkeel shared --request examples/agent/selection/shared-edge.json --json
uvkeel shared --request examples/agent/selection/shared-uv.json --json
uvkeel select --request examples/agent/selection/select-edge.json --json
uvkeel select --request examples/agent/selection/select-vertex.json --json
uvkeel relax --request examples/agent/selection/relax.json --json
uvkeel quality --request examples/agent/selection/recheck.json --json
```

The first job finds position IDs 0, 5 and 7. The last three jobs select the panel center, move its four corner entries and verify the edit.

## Group packing

Require `pack_groups` in `uvkeel describe --json`. Run from the source root after a release build with the executable on PATH. Choose a new output directory on repeats and update the check path.

```sh
uvkeel pack --request examples/agent/group-pack.json --json
uvkeel check --request examples/agent/group-check.json --json
```

Use the same [group array](../examples/agent/groups.json) in both jobs. Supply a relative path in `inputs.groups` or embed the array once per job as `params.groups`. The file uses the same schema and size limit as the inline form. Group names are unique. Reserve `_unassigned` for omitted IDs. Each chart ID must exist in the input and can belong to at most one group. IDs may be sparse. The array order specifies placement even when face order differs.

| Group layout | Meaning | Default rotation |
| --- | --- | --- |
| `free` (default) | Place each chart independently. Unlisted IDs also use this layout. | Global `rotation` or `auto` |
| `row` | Move along +U in list order. Align bottoms, centers or tops. | `fixed` |
| `column` | Move along +V in list order. Align left edges, centers or right edges. | `fixed` |
| `grid` | Set `columns` from 1 to the number of charts. Fill each row from the bottom left. | `fixed` |
| `preserve` | Keep existing relative offsets and shapes. Translate and scale the group together. Internal gaps scale too. | `fixed` |
| `pinned` | Keep the original normalized Float32 coordinates. Search around them at the same resolution. | `fixed` required |

![With rotation fixed, free moves charts 1 and 2 separately, preserve scales the pair together, and pinned keeps both at their original UVs.](figures/placement.svg)

Compare the same [three charts](../examples/agent/placement/blocks.json) with `rotation:"fixed"` throughout. Only the layout of charts 1 and 2 changes between requests. Chart 3 remains free. The last job checks the pins against the input. Expect `moved_pins:0`.

```sh
uvkeel pack --request examples/agent/placement/free.json --json
uvkeel pack --request examples/agent/placement/preserve.json --json
uvkeel pack --request examples/agent/placement/pinned.json --json
uvkeel check --request examples/agent/placement/check.json --json
```

### Set and verify constraints

1. Set `resolution_px` explicitly. `padding_px` is the minimum between distinct chart IDs, including members of the same group. `border_px` is the independent edge margin and defaults to `padding_px`. Keep both below half the shorter edge. Leave `boxes_only` false for contour and cavity searches.
2. Set group `rotation` to `fixed` to retain the original grain direction, `quarter` for quarter turns, or `auto` for hull alignment and turns. A rigid group rotates as one unit. Only `pinned` locks absolute coordinates. Pins need normalized input and the same source and destination dimensions.
3. For ordered layouts, `keep_order` defaults to true. False sorts by descending source bounding area. `align` defaults to bottom left and positions each chart inside its cell. Set `gap_px` to the desired cell gap, at least `padding_px`. The packer adds a 0.008 px rounding guard. `distribute` defaults to `gaps`. Use `centers` for a constant center pitch along distributed axes, with the requested gap as a minimum.
4. For moving groups, `density_scale` multiplies the common linear scale. Set `max_scale` to cap pixels per source unit for that group. A cap can limit the entire moving set. Both values are positive. A pinned group requires unit density and no cap. With normalized inputs one source unit equals one original pixel. Optional `surface_area_m2` supplies the total physical area of the group's faces for measuring density.
5. Request `params.preview_svg:true` to produce `layout.svg`. Follow the manifest for the complete artifact list. `layout.json` accompanies grouped packs, previews and layout reuse. It records group colors, area, fill percentage, linear scale, per-chart rotation, verification and root-mean-square pixels per metre (null without surface area). `charts.json` retains the original face IDs, corner order, weld groups and source binding.
6. For a separate audit, give `check` the saved `inputs.charts` and the original `inputs.reference_charts`. Reuse the groups, global rotation and both integer margins, including padding (pack defaults to 4, check to 0). Require `passed:true`, `complete:true` and `constraints_passed:true` in the appropriate response fields. The checker reconstructs similarities and a common scale from stored corners, with a Float32 tolerance. Pin coordinates must match the original rounded values. Layout failures use `UV_ROTATION`, `UV_ALIGNMENT`, `UV_DENSITY`, `UV_SHAPE` and `UV_PIN_MOVED`. A geometry-only check needs no reference or groups.

Unknown IDs, repeated assignments, invalid pins and conflicting settings exit 2. A failed search exits 1 with `NO_VALID_LAYOUT`. Inspect `error.field` and `error.target` for the group or conflicting chart IDs when identified. A list of participating groups indicates a joint search failure with no isolated cause. A budget-limited failure does not prove that every layout is impossible. Failed packs publish nothing. Search budgets and input order can affect the best verified fill.
