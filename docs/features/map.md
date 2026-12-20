# Project a mesh or reuse its UVs

Projects, unfolds or reuses mesh UVs. Every method writes normalized coordinates.

Run `uvkeel map --request examples/agent/revision/map.json --json`. The plane example writes two charts and weld groups to `charts.json`. One corner has V = −0.075. Normalized UVs can lie outside 0–1.

Choose [`params.mapping`](../cli.md#choose-a-mapping-method). `plane` uses one frame. `faces` uses a frame per flat patch. For `space:"local"` use `unwrap` with `mode:"planar"`. `edit` reuses stored UVs. Use `inputs.seams` for explicit cuts.

`self_overlaps` counts charts that failed the internal check, including collapsed faces. Run `quality` for overlapping triangle pairs. Use `check` after packing for overlap between charts.

[All features](../usage.md) · [Flatten a mesh into local UV charts](unwrap.md) · [Check UVs within each chart](quality.md) · [Return UVs to the source mesh](uv_attachment.md)
