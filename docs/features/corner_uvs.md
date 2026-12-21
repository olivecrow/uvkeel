# Read per-corner UV coordinates

Each triangle has three ordered UV pairs. A mesh vertex can have a different UV on each seam side.

In [two.json](../../examples/agent/two.json), the two entries in `chart_ids` correspond to six entries in `corners`. Flat corner `3 × triangle_id + k` is local corner `k` for `k` from 0 to 2.

Keep face and corner order across mesh and chart files. Reordering positions alone cannot recover split UVs. Inspect the [edges on a texture](overlay.md) with the same weld groups and chart IDs.

[All features](../usage.md) · [Look up matching vertices or edges](shared.md) · [Return UVs to the source mesh](uv_attachment.md)
