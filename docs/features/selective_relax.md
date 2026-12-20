# Choose what can move during relaxation

Relax fixes boundaries by default. Pins can lock a mesh vertex or one UV copy.

Use `params.charts:[7]` to edit chart 7 or `"violations"` for charts above distortion limits. `pinned_vertices:[0]` fixes mesh vertex 0 on selected charts. `pinned_corners:[0]` fixes the UV vertex at the first triangle corner. Other seam copies stay independent.

`boundary:"free"` keeps material edges locked by default. If those UVs may move, `lock_material_boundaries:false` releases that lock while keeping material assignments. Split copies move independently. Explicit seam endpoints stay fixed.

`fixed_boundary_charts` holds the listed outlines during relaxation. With an explicit `charts` list, include only selected IDs in `fixed_boundary_charts`. With `"violations"` you can keep the full list of required outlines. [Packing](pinned_charts.md) has separate placement rules.

[Inspect vertex locks](vertex_locks.md) before editing. For `all_fixed`, no vertex can move. [Review chart decisions](../revisions.md#if-relaxation-stalls) before retrying.

[All features](../usage.md) · [Reduce distortion in existing UVs](relax.md) · [Restrict relaxation to saved elements](element_selection.md)
