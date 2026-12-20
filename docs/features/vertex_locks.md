# Find out why a UV vertex is fixed

Shows why each UV vertex would be fixed during relax. Writes no files.

Run `uvkeel vertex_locks --request examples/agent/revision/vertex-locks.json --json`. Chart 7 has four fixed vertices and one free center. Position 0 lists `pinned_vertex`, `material_boundary` and `fixed_boundary`.

**Before a constrained edit or retry**

1. Query the current UVs **before disabling any lock**. Copy the [relax job](../../examples/agent/revision/relax.json) without `output_dir`. Use the previous settings when resuming, or start with required constraints and defaults. The query only reports locks active under those settings.
2. In [quality](chart_quality.md), read `axis_ratio.worst.triangle_id` for each chart over the limit. For triangle `t`, add `3*t`, `3*t+1` and `3*t+2` to `params.vertex_corners` in the query. Batch faces in one request.
3. Match each ID in `result.vertices[].corners`. Read all `reasons`. `fixed` prevents movement, `soft` resists it and `free` allows it. Totals alone cannot identify a face.

For large results, `limit` defaults to 128 rows and accepts 1–16384. Pass `result.next_offset` as `params.offset` until null. For outline checks, query just the protected charts and keep rows with `boundary:true`.

[Triangle 1](../../examples/agent/revision/worst-face.json) uses `vertex_corners:[3,4,5]`. Corners 3 and 4 are fixed. Corner 5 belongs to the free center whose first `corner` is 2.

`boundary:"free"` still locks material edges by default. Change only [permitted constraints](selective_relax.md). See [all reasons and filters](../revisions.md#inspect-vertex-locks).

## Collect corners in PowerShell

From the package root in PowerShell 7, expect exit 3 from `quality` and `[3,4,5]` in `$corners`. For a real job, reuse its parsed quality reply as `$q`.

```powershell
$q = .\uvkeel.exe quality --request examples/agent/revision/quality.json --json | ConvertFrom-Json
$corners = @(foreach ($c in $q.result.charts) {
    if ($c.axis_ratio.over_percent -gt 0) {
        $first = 3 * $c.axis_ratio.worst.triangle_id
        $first..($first + 2)
    }
})
```

If the list is empty, skip this axis check. Otherwise set `params.vertex_corners` to `$corners` in the query only. Keep the original `relax` job for editing.

[All features](../usage.md) · [Inspect shared elements](shared.md) · [Choose what can move](selective_relax.md) · [Relax existing UVs](relax.md)
