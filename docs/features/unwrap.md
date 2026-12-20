# Flatten a mesh into local UV charts

Flattens a mesh into local UV charts in charts.json. Charts may overlap.

Run `uvkeel unwrap --request examples/agent/revision/unwrap.json --json`. The panel produces two charts with `space:"local"`. Each triangle keeps its corner order. No atlas placement is attempted.

Use `mode:"planar"` for independent local coordinates on each connected flat patch. Index and material splits stay separate. For normalized patches use `map` with `mapping:"faces"`.

Other modes include `auto` for angle cuts, `seams` for existing UV boundaries and `manual` to skip angle cuts. `repaired` counts triangles that needed extra chart splits. Run `quality` before packing.

[All features](../usage.md) · [Project a mesh or reuse its UVs](map.md) · [Check UVs within each chart](quality.md) · [Fit charts into one atlas](pack.md)
