# Fit UVs to a trim band

Fit, stretch or tile charts in a normalized rectangle with a pixel inset.

Run `uvkeel align --request examples/agent/align/trim.json --json`. The [example](../../examples/agent/align/trim.json) constrains chart 7 to y = 2–30 px on the 160 px high atlas. Check the saved coordinates and leave room for the required margins.

Set `trim_rect:[u0,v0,u1,v1]` inside 0–1 with positive extents. `trim_fit` defaults to `fit` (uniform and centered). `stretch` scales each dimension separately. `tile_u` requires the full U span, `tile_v` the full V span. Only tiled fits accept `trim_axis` (source longitudinal axis, `u` by default or `v`). The repeat axis can extend outside the tile. `trim_inset_px` defaults to zero on clamped axes. Final offsets must keep those axes inside their inset.

Use normalized coordinates. Choose trim fitting separately from density normalization, common axis alignment or grid snapping. Fitting replaces absolute scale. Each selected chart fits the same rectangle, so inspect overlaps. Invalid spans, insets and escaping offsets can return `TRIM_OUT_OF_BOUNDS`.

[All features](../usage.md) · [Map](map.md) · [Align](align.md) · [Transforms](chart_transforms.md)
