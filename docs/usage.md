# UVKeel feature index

Run `uvkeel describe --json` first. Use a name with `uvkeel <name> --request job.json --json` only when it appears in `operations`. Each job reads files and leaves its inputs intact. Older packages may support fewer jobs.

A **chart** is one UV island. An **atlas** is the texture tile shared by the packed charts. **Local** charts have separate coordinate systems. **Normalized** UVs use the texture width and height as units. They can still need packing.

[Quick start](../AGENTS.md#quick-start) · [Build and download](../README.md) · [File formats](cli.md) · [Worked example](revisions.md)

## Inspect the installed build

- [`describe`](features/describe.md) — Lists jobs and options. Each job schema shows inputs, defaults, outputs and file writes.

```sh
uvkeel describe check --schema --json
uvkeel describe --features --json
uvkeel describe --feature check --json
```

The last two commands require `documentation` in discovery. The guide list labels each entry as an `operation`, `capability`, `command` or `library`. The text is embedded in the executable.

## Choose a job

| Job | What it does |
| --- | --- |
| [`unwrap`](features/unwrap.md) | Flattens a mesh into local UV charts in charts.json. Charts may overlap. |
| [`map`](features/map.md) | Projects, unfolds or reuses mesh UVs. Every method writes normalized coordinates. |
| [`align`](features/align.md) | Moves selected charts in place using their saved coordinates, without unwrapping or packing. |
| [`quality`](features/quality.md) | Finds flips, collapsed faces and overlap per chart. Add a mesh for distortion. |
| [`shared`](features/shared.md) | Lists matching vertices or edges by index, XYZ or UV. Writes no files. |
| [`select`](features/select.md) | Saves vertices or edges to selection.json for relax. UVs stay in place. |
| [`vertex_locks`](features/vertex_locks.md) | Shows why each UV vertex would be fixed during relax. Writes no files. |
| [`relax`](features/relax.md) | Tries to reduce distortion on selected UVs. Saves UVs and a report. |
| [`pack`](features/pack.md) | Fits whole charts into one 0–1 atlas with pixel gaps. Writes charts.json. |
| [`check`](features/check.md) | Checks atlas bounds, overlap, collapsed faces and pixel gaps. |
| [`overlay`](features/overlay.md) | Draws saved UV edges on a copy of a PNG without repacking. |
| [`regions`](features/regions.md) | Exports chart masks, parts, materials and transforms to regions.json. |

Use `align` directly for chart transforms. For distortion, run `quality`, then `relax` on chart IDs and recheck. Use `shared`, `select` or `vertex_locks` only for matching, element-level scope or constraint diagnosis. Run `check` on the saved atlas and `quality` again after rounding.

### Inspect a texture or layout

Use [overlay](features/overlay.md) with a PNG and existing UVs to see seams against the actual texture. Use [layout_svg](features/layout_svg.md) during packing to distinguish filled groups. Neither image establishes a passing atlas. Check [spacing](features/check.md) and [chart quality](features/quality.md) separately.

## Capabilities used by jobs

These names describe data or options. Follow the link for a request that uses each one.

### Request and mesh conventions

- [`file_jobs`](features/file_jobs.md) — Paths start beside the job file. Writes go to a new folder with a keel_result.json manifest.
- [`stdin`](features/stdin.md) — Reads one request and returns one JSON reply. Paths start at the working directory.
- [`corner_uvs`](features/corner_uvs.md) — Each triangle has three ordered UV pairs. A mesh vertex can have a different UV on each seam side.
- [`uv_attachment`](features/uv_attachment.md) — A mesh handoff adds uv_attachment.json for normalized UVs, with source part and corner IDs.

### Inspection and editing options

- [`chart_transforms`](features/chart_transforms.md) — Map and align share chart orientation, density, flips, rotation, scale and offsets.
- [`trim`](features/trim.md) — Fit, stretch or tile charts in a normalized rectangle with a pixel inset.
- [`stack`](features/stack.md) — Stack complete identical or mirrored charts while keeping distinct chart IDs.

- [`chart_quality`](features/chart_quality.md) — With a mesh, quality reports the worst face and surface area above each distortion limit.
- [`shared_elements`](features/shared_elements.md) — By default, shared and select match exact XYZ. Both edge endpoints must match, in either order.
- [`element_selection`](features/element_selection.md) — A saved selection restricts relax to chosen vertices or edge endpoints. Locks still apply.
- [`selective_relax`](features/selective_relax.md) — Relax fixes boundaries by default. Pins can lock a mesh vertex or one UV copy.

### Packing and verification options

- [`pack_groups`](features/pack_groups.md) — Pack can arrange rows, columns or grids, move charts together, or fit them independently.
- [`pinned_charts`](features/pinned_charts.md) — Pack keeps pinned charts at their original UVs and places other charts around them.
- [`border_px`](features/border_px.md) — Pack, check and regions use border_px at tile edges and padding_px between charts.
- [`cpu`](features/cpu.md) — Limit packing time, attempts and CPU workers. A fill target can stop the search early.
- [`layout_svg`](features/layout_svg.md) — Pack can add a color preview in layout.svg and placement metrics in layout.json.
- [`layout_check`](features/layout_check.md) — Adding reference_charts to check verifies shape, rotation, density, alignment and pins.
- [`layout_reuse`](features/layout_reuse.md) — Stable packing preserves unchanged UVs. Occupancy mode may move them to improve fill.
- [`layout_changes`](features/layout_changes.md) — Pack with history writes changes.json with displacement and affected UV rectangles.
- [`uv_regions`](features/uv_regions.md) — In regions.json, pixel spans give exact coverage. Bounding boxes can include empty pixels.

## Library interfaces

- [`rust`](features/rust.md) — Call uv_tools with mesh and UV buffers to get results in memory without launching the CLI.
- [`c_abi`](features/c_abi.md) — The Windows x64 DLL fills caller-owned buffers for unwrap, map, pack and validation.
