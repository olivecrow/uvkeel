# Project a mesh or reuse its UVs

Projects, unfolds or reuses mesh UVs. Every method writes normalized coordinates.

Run `uvkeel map --request examples/agent/revision/map.json --json`. The plane example writes two charts and weld groups to `charts.json`. One corner has V = −0.075. Normalized UVs can lie outside 0–1.

Choose [`params.mapping`](../cli.md#choose-a-mapping-method). `plane` uses one frame. `faces` uses a frame per flat patch. For `space:"local"` use `unwrap` with `mode:"planar"`. `edit` reuses stored UVs. Use `inputs.seams` for explicit cuts.

`self_overlaps` counts charts that failed the internal check, including collapsed faces. Run `quality` for overlapping triangle pairs. Use `check` after packing for overlap between charts.

## Choose the projection

- `mapping:"unwrap"` defaults to `mode:"auto"`. Use `hard_angle_deg` only for auto. The [manual example](../../examples/agent/align/manual.json) skips angle cuts. It still honors explicit seams. The earlier `align_world_up:true` is an unwrap setting. Choose `align:"world_up"` for post-projection orientation.
- Plane and box take nonparallel `u_axis` and `v_axis`. Cylindrical and spherical use nonparallel `axis` and `seam_direction`. A positive `radius` sets metres, zero infers it. Positive `circumference_repeats` sets U in texture widths. Cylinder repeats replace radius, so omit a positive cylinder radius then. A sphere still uses radius for latitude. `tile_origin` is an XYZ point in metres for projections.
- Run `uvkeel map --request examples/agent/align/map.json --json`. The [strip example](../../examples/agent/align/map.json) uses `active_edge:[3,0]` in original zero-based OBJ position order. Expect two recovered quads and one fallback triangle. `fallback` defaults to `reject`. Use `faces` or `unwrap` for unrecovered faces. With unwrap fallback the cut mode and its applicable settings also apply there.
- Run `uvkeel map --request examples/agent/align/edit.json --json` to [edit existing mesh UVs](../../examples/agent/align/edit.json). Mesh mapping creates fresh chart and weld IDs. Use [align](align.md) to keep a saved partition. Both accept [chart transforms](chart_transforms.md), [trim fitting](trim.md), [stacking](stack.md), `align_u`, `align_v` and `snap_px`. Recovered grid sides and seam pairs refer to original positions even when UV copies split.

## Validate edits

Inapplicable projection settings, nonpositive scales, invalid edge IDs and invalid trim bands fail before publication. New edit controls check Float32 precision, internal overlap and mixed winding. Mirrored charts are counted. Normalized projections can overlap each other before packing. Review `other_overlaps`, which excludes only confirmed stack copies. Existing projection-only jobs retain their diagnostic output for edge-on faces.

The indexed map interface supports manual cuts. The older C unwrap entry point accepts only modes 0–2. See [C ABI](c_abi.md).

[All features](../usage.md) · [Flatten a mesh into local UV charts](unwrap.md) · [Check UVs within each chart](quality.md) · [Return UVs to the source mesh](uv_attachment.md)
