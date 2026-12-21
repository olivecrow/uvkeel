# Look up matching vertices or edges

Lists matching vertices or edges by index, XYZ or UV. Writes no files.

With an OBJ, pass the [author’s island IDs](../../examples/agent/selection/islands.json) as `inputs.chart_ids` from the first query. Otherwise UVKeel infers IDs. Keep the same file and size for `select` and `relax`.

Run `uvkeel shared --request examples/agent/selection/shared-vertex.json --json`. Mesh vertex 0 returns position IDs 0, 5 and 7 on three charts because their XYZ values coincide.

Group `elements` by `reference_corner`. Inspect `chart_id`, `same_mesh`, `vertices` and `incidents`. For edges, `reversed` gives the endpoint order. Follow `next_offset` until null.

[All features](../usage.md) · [Choose index, XYZ or UV matching](shared_elements.md) · [Save vertices or edges for a later edit](select.md)
