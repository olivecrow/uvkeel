# Decode chart masks and neighbors

In regions.json, pixel spans give exact coverage. Bounding boxes can include empty pixels.

The reply gives totals. In `regions.json`, find the entry in `charts` by `chart_id`. Read `surfaces` for part and material labels and `runs_px` for the mask. Each `[y,x0,x1]` includes x0 and excludes x1, measured from the bottom left. For example, `[3,1,6]` covers five pixels on row 3.

`neighbors` lists shared mesh edges. `texel_neighbors` lists nearby pixel coverage. Use the [transform and mask example](../revisions.md#export-regions) to map source UVs to atlas pixels.

[All features](../usage.md) · [Export the pixels covered by each chart](regions.md) · [Find moved charts and rebake candidates](layout_changes.md)
