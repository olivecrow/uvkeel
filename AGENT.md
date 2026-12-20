# UVKeel · agent quick start

Run `uvkeel describe --json` once per build. **Call `describe` directly, without `--request`.** Require `interface_version:1` and the names you need in `operations` and `features`. Some jobs still require a source build. See the [feature index](docs/usage.md) or `uvkeel --help`.

- If `documentation` is present, `uvkeel describe --features --json` lists guides by kind. Only `operation` entries accept jobs. Read one offline with `uvkeel describe --feature check --json`.
- Get names, units and defaults with `uvkeel describe quality --schema --json`.
- For names in `operations`, run `uvkeel <op> --request job.json --json`. Paths start beside the job file. For restricted writes, use an absolute `output_dir` inside the allowed folder. Choose a new directory and follow `artifacts`. [PowerShell job example](docs/cli.md#send-a-job-from-powershell).

## Make or revise UVs

A **chart** is one UV island. Local charts may overlap. Normalized UVs can still lie outside the tile. In [charts.json](docs/cli.md#input-files), triangle `t` has `chart_ids[t]` and three UV pairs starting at `corners[3*t]`.

1. Start with [existing UVs](examples/agent/revision/raw.json) or [choose the output space](docs/cli.md#choose-a-mapping-method). For local flat patches use [`unwrap`](examples/agent/revision/unwrap.json) with `mode:"planar"`. Every [`map`](examples/agent/revision/map.json) method, including `faces`, writes normalized UVs. Verify `space` in `charts.json`.
2. [`quality`](examples/agent/revision/quality.json) finds flips, collapsed triangles and overlap within each chart. Add the matching mesh for distortion. Read `result.problem_charts` and `result.summary.axis_ratio` for the worst face and affected area.
3. **Check constraints before editing or retrying.** Run [`vertex_locks`](docs/features/vertex_locks.md) on the current UVs with the original `relax` settings or defaults. [Inspect each failing chart's worst face](docs/revisions.md#inspect-vertex-locks) before releasing any locks. Even `boundary:"free"` keeps material edges locked by default.
4. Run [`relax`](examples/agent/revision/relax.json) on selected charts or use `params.charts:"violations"` for charts above distortion limits. Its comparison covers selected charts only. [Recheck all charts](examples/agent/revision/recheck.json). Review [chart decisions](docs/revisions.md#if-relaxation-stalls) before adding iterations.
5. Run [`pack`](examples/agent/revision/pack.json) after local edits. For a [fill goal](docs/features/cpu.md), set `target_percent` and `max_seconds`. Leave `max_attempts` at 0 and verify `result.fill_percent`. For revisions, [stable reuse](examples/agent/revision/reuse.json) freezes unchanged charts and reports rebake areas in `changes.json`.
6. Run [`check`](examples/agent/revision/check.json) on saved UVs for overlap, collapse, bounds and spacing at delivery size. Repeat [quality](examples/agent/revision/final-quality.json) after rounding. [`regions`](examples/agent/revision/regions.json) exports covered pixels, surface labels and transforms.

**Repeat both margins in `pack`, `check` and `regions`.** `padding_px` separates charts. `border_px` protects the tile edge and defaults to the gap. For `regions`, copy just the margins from `check`. Omit `resolution_px`, groups and rotation. The saved atlas supplies its size.

![Relax centers one vertex on chart 7. Pack then fits charts 7 and 91 into a 512 by 256 atlas.](docs/figures/workflow.svg)

[Run this example](docs/revisions.md#run-the-example). Four corners refer to the same center vertex. Moving it lowers the peak axis ratio from 1.69 to 1.00. Chart 91 stays unchanged until packing.

## Find and select shared elements

For an OBJ with a file of island IDs, set `inputs.chart_ids` to its path **from the first lookup**. An OBJ alone gets inferred IDs. Reuse the same file and `params.resolution_px` through `shared`, `select`, `vertex_locks` and `relax`.

Require `shared_elements` and `element_selection`. [Inspect matches](examples/agent/selection/shared-vertex.json) with `shared`. Save the requested elements with `select`. Set `include_shared:true` to add matches. Neither job edits UVs.

```sh
uvkeel shared --request examples/agent/selection/shared-edge.json --json
uvkeel select --request examples/agent/selection/select-edge.json --json
uvkeel vertex_locks --request examples/agent/selection/vertex-locks.json --json
```

The example selects two edges. All four UV endpoints report `fixed_boundary`. To inspect a planned edit, reuse the `relax` inputs and parameters without `output_dir`. Read [`result.vertices[].reasons`](docs/revisions.md#inspect-vertex-locks) for every active lock.

Use zero-based position IDs in `vertices` or `edges`. For positive OBJ indices, subtract one. For a specific UV side, use a returned `corner` in `vertex_corners` or `edge_corners`. The default `match_by:"position_3d"` finds exact XYZ duplicates. Use `"mesh"` for index identity or `"position_uv"` for [stacked UVs](examples/agent/selection/shared-uv.json). [Compare both endpoints](docs/cli.md#vertex-and-edge-selection), `chart_id`, `same_mesh` and `reversed`.

[Select a vertex](examples/agent/selection/select-vertex.json), then [relax the selection](examples/agent/selection/relax.json) using `inputs.selection` and `params.charts:"selection"` on the same revision. Each chart moves independently. Locks still apply.

## Inspect existing UVs against a PNG

Require `overlay` in `operations`. Run `uvkeel overlay --request examples/agent/overlay/cyan.json --json` directly. The [job](examples/agent/overlay/cyan.json) reads normalized charts and a matching texture. For an OBJ with UVs, replace `inputs.charts` with `inputs.mesh`. Keep any mesh chart ID sidecar. Supply a fresh `output_dir`.

Read `overlay.png` beside its manifest. To compare colors with unchanged UVs run the [pink job](examples/agent/overlay/pink.json) and match the UV revision. [Overlay options](docs/features/overlay.md) control width, opacity and interior edges. Use [layout.svg](docs/features/layout_svg.md) for filled groups during packing. Keep `check` for the read-only verdict.

## Check a finished OBJ

Save this job beside a triangulated OBJ with UVs.

```json
{"interface_version":1,"request_id":"uv-1","inputs":{"mesh":"model.obj"},"params":{"uv_channel":"uv0","resolution_px":[2048,2048],"padding_px":4}}
```

Run `uvkeel check --request job.json --json`. Set the actual delivery margins. `padding_px` defaults to 4 in `pack` and 0 in `check` and `regions`.

For `quality` and `check`, require exit 0, `ok:true` and `passed:true`. Exit 3 means the audit ran and found violations (`ok:true`, `passed:false`). Exit 2 means fix the request. Exit 1 means execution or validation could not finish. Read `error.code` or `diagnostics`.

With `pack_groups`, reuse the [rules](examples/agent/groups.json) in [pack](examples/agent/group-pack.json) and [check](examples/agent/group-check.json). Supply the original `reference_charts` to check placement. [Compare group layouts](docs/cli.md#group-packing) for grain, relative offsets and absolute pins.

Return chart IDs, channel, dimensions and revision IDs. Review tangents, dilation, shading and bake coverage when UVs or geometry change.
