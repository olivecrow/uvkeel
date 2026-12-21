# Save vertices or edges for a later edit

Saves vertices or edges to selection.json for relax. UVs stay in place.

Run `uvkeel select --request examples/agent/selection/select-edge.json --json`. With `include_shared:true` the example saves edges at corners 0 and 6 on charts 17 and 42. Omit the flag to keep only corner 0. Keep `inputs.chart_ids` and `params.resolution_px` from the lookup. Use a fresh output directory.

Set top-level `dry_run:true` and omit `output_dir` to preview without writing. The saved file always includes all selected elements, even when the reply spans pages.

[All features](../usage.md) · [Look up matching vertices or edges](shared.md) · [Choose index, XYZ or UV matching](shared_elements.md) · [Restrict relaxation to saved elements](element_selection.md)
