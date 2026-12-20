# Restrict relaxation to saved elements

A saved selection restricts relax to chosen vertices or edge endpoints. Locks still apply.

[Select the panel center](../../examples/agent/selection/select-vertex.json). Pass the saved file as `inputs.selection` with `params.charts:"selection"` to [relax](../../examples/agent/selection/relax.json). Expect four changed corners and a passing [recheck](../../examples/agent/selection/recheck.json).

After [selecting both edges](../../examples/agent/selection/select-edge.json), run `uvkeel vertex_locks --request examples/agent/selection/vertex-locks.json --json`. All four endpoints are fixed by the boundary. [Inspect the reasons](vertex_locks.md) before changing any lock.

Each chart moves independently. Keep the same mesh, UVs, `chart_ids` file and size. Select again if the revision changes.

[All features](../usage.md) · [Save vertices or edges for a later edit](select.md) · [Reduce distortion in existing UVs](relax.md) · [Choose what can move during relaxation](selective_relax.md)
