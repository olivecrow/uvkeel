# Choose index, XYZ or UV matching

By default, shared and select match exact XYZ. Both edge endpoints must match, in either order.

Use `match_by:"mesh"` for identical source indices, `"position_3d"` for coincident positions or `"position_uv"` for equal UVs on potentially unrelated surfaces.

For [outgoing corner 0](../cli.md#vertex-and-edge-selection), index matching finds only 0. The [XYZ job](../../examples/agent/selection/shared-edge.json) finds 0 and 6. The [UV job](../../examples/agent/selection/shared-uv.json) finds 0 and 12.

OBJ positions 5 and 6 become `edges:[[4,5]]`. A vertex query at `vertices:[5]` also finds a point on Near. Its other endpoint differs, so the edge query excludes it. No vertices are welded.

[All features](../usage.md) · [Look up matching vertices or edges](shared.md) · [Save vertices or edges for a later edit](select.md)
