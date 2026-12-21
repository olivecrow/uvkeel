# Orient and transform UV islands

Map and align share chart orientation, density, flips, rotation, scale and offsets.

Run `uvkeel align --request examples/agent/align/transform.json --json`. This [example](../../examples/agent/align/transform.json) scales U by half on chart 7, flips it and turns it 90° counterclockwise. The 60 × 40 px panel becomes 40 × 30 px. Its center shifts by (10, 4) pixels. Check the other IDs and their unchanged coordinates.

1. Choose `align` from `none` (default), `longest_edge` (longest boundary toward +U), `bounds` (minimum-area box), `world_up` (integrated world +Y toward +V) and `rectify` (recover a rectangular quad grid). A [rectify request](../../examples/agent/align/rectify.json) can orient a recovered side toward +U with `active_edge`, two directed zero-based original position indices. A diagonal is invalid. Saved charts that would split into multiple grids are rejected.
2. [Normalize density](../../examples/agent/align/density.json) with `normalize_density:true` and `pixels_per_metre` (default 256). The example uses 32 px/m and yields a 48 × 32 px panel. Density, world up and rectification need a matching mesh. Supply its positions in metres in the intended world frame. An undefined world height gradient cannot define a direction.
3. Set positive `scale:[u,v]`, `flip_u`, `flip_v` and `rotate_deg`. Scale and flips precede counterclockwise rotation about each oriented bounds center. Pixel distances respect rectangular textures. [Trim fitting](trim.md) and [stack matching](stack.md) follow.
4. `offset_px:[x,y]` and `offset_uv:[u,v]` add together. U points right and V points up. [Axis alignment and grid snapping](align.md) translate the result last.

A whole mirrored chart is reported separately. Inspect the winding before use. `UV_FOLD` rejects mixed winding or internal overlap. `UV_PRECISION` rejects Float32 collapse, sign changes or a storage error above 1/32 px. Never rely on these checks to certify spacing.

[All features](../usage.md) · [Map](map.md) · [Align](align.md) · [Quality](quality.md)
