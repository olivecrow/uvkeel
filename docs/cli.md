# UVKeel JSON jobs

[Quick start](../AGENT.md) · [Two-island files](../examples/agent/) · [Library calls](integration.md)

Run `uvkeel <op> --request job.json --json`. Substitute `-` for stdin and close it after one UTF-8 document. Paths start at the job file, or the working directory for stdin. A nested file owns its own paths. Use `uvkeel describe <op> --schema --json` for defaults, units and limits. Send geometry in files.

| Operation | Input | Output |
| --- | --- | --- |
| `unwrap` | `inputs.mesh`, optional `params.mode` and `hard_angle_deg` | Local charts in original corner order |
| `map` | `inputs.mesh`, optional `inputs.seams` and `params.mapping` | Normalized coordinates, chart IDs and weld groups |
| `pack` | `inputs.charts`, optional `resolution_px` and `padding_px` in `params` | Normalized float32 coordinates and fill percentage |
| `check` | One of `inputs.mesh` or `inputs.charts` | Read-only audit of stored normalized coordinates |

Use a fresh `output_dir` for each writing job. Read the relative paths in `artifacts`. A successful write includes `charts.json` and `keel_result.json`. A null verdict means the job supplied no independent quality check. Run `check` on `charts.json` with the desired margin. A completed failure exits 3. `CHECK_INCOMPLETE` exits 1 and has no verdict. Inspect the manifest before retrying an interrupted write.

## Input files

- **OBJ** — Use triangles, positions in metres and consistent face UV indices when UVs are present. A bare OBJ exposes `uv0`. For padding, sharing a position edge and both texture indices joins two faces. To override ambiguous islands, supply `inputs.chart_ids` as a file of one nonnegative integer per triangle. `inputs.seams` for mapping is a file such as `[[0,2]]` using zero-based position indices.
- **Charts** — [two.json](../examples/agent/two.json) shows the local form. Three consecutive `[u,v]` entries belong to one triangle. Normalized files add `uv_channel` and `resolution_px` as `[width,height]`. Packing normalized inputs restores pixel proportions before fitting. Preserve any `source` reference.
- **UV handoff v1** — Use `uv_handoff_export.json` as `inputs.mesh`. Keep its companion files together. Verify the actual OBJ channel with `params.uv_channel` on `check` or `params.source_channel` on `map` and `unwrap`. On `map` and `pack`, `params.uv_channel` names the output. Bound outputs also include `uv_attachment.json` for the original part and variant. Keep the original handoff available while processing its charts.

Each diagnostic groups a finding type. Counts cover the entire check. Triangle examples use zero-based indices. A sampled list carries `truncated:true` and `diagnostics_total`. Never treat a truncated computation as a clean check.
