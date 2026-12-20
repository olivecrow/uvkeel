# Read distortion by surface area

With a mesh, quality reports the worst face and surface area above each distortion limit.

In the [quality job](../../examples/agent/revision/quality.json), `max_axis_ratio:1.5` flags chart 7. Read `result.summary.axis_ratio`. `max` is the peak, `worst` locates it and `over_percent` is the surface share above this limit. The `examples` sample can omit the worst face. An axis ratio of 1 means equal stretch in both principal directions.

`over_percent` divides the area above the limit by total 3D area. Collapsed UVs add to total area only. Flipped faces still have distortion samples. Check both counts even at 0% over the limit.

`over_limit_percent` counts each face once across distortion limits. See [metric definitions](../revisions.md#measure).

Before editing, find each failing chart's `axis_ratio.worst.triangle_id` in `result.charts`. [Inspect its three UV vertices](vertex_locks.md) for locks. The global worst face may be free while another chart is constrained.

[All features](../usage.md) · [Check UVs within each chart](quality.md) · [Choose what can move during relaxation](selective_relax.md)
