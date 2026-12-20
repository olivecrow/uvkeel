# Export the pixels covered by each chart

Exports chart masks, parts, materials and transforms to regions.json.

After [packing and checking the panel](../revisions.md#run-the-example), run `uvkeel regions --request examples/agent/revision/regions.json --json`.

Use the matching mesh, saved atlas and exact pre-pack `reference_charts`. Copy only `padding_px` and `border_px` from the placement settings. The example uses 4 and 2. Omitting the border would require 4 px at the edge.

Omit `resolution_px`, `groups` and `rotation`. The atlas supplies the size. See [which settings to carry over](../revisions.md#export-regions).

Expect two entries in `regions.json`. Find each by `chart_id`. Match `mesh_revision` and `packing_revision` before using `runs_px` as a mask. This UV coverage report never requests texture deletion or baking.

[All features](../usage.md) · [Decode chart masks and neighbors](uv_regions.md) · [Verify a saved atlas](check.md) · [Find moved charts and rebake candidates](layout_changes.md)
