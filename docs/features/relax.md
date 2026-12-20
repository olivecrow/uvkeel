# Reduce distortion in existing UVs

Tries to reduce distortion on selected UVs. Saves UVs and a report.

Run `uvkeel relax --request examples/agent/revision/relax.json --json`. One center vertex moves on chart 7, changing four entries in `charts.json`. Chart 91 stays fixed. The solver keeps the original UVs if it finds no acceptable improvement.

Before a constrained edit or retry, [inspect the worst faces](vertex_locks.md) with `vertex_locks` using the same inputs and settings. Even a partly locked chart can miss its target.

`before` and `after` cover selected charts only. If progress stalls, read [`charts[].reason`](../revisions.md#if-relaxation-stalls) in `relax.json` before raising iterations.

Recheck the full file with `uvkeel quality --request examples/agent/revision/recheck.json --json`. Expect `passed:true`.

[All features](../usage.md) · [Choose what can move during relaxation](selective_relax.md) · [Restrict relaxation to saved elements](element_selection.md) · [Check UVs within each chart](quality.md)
