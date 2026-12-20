# Repack changes around an existing layout

Stable packing preserves unchanged UVs. Occupancy mode may move them to improve fill.

After [packing the panel](../revisions.md#run-the-example), run `uvkeel pack --request examples/agent/revision/reuse.json --json`. Use `inputs.charts` for the revised input, `previous_charts` for the old atlas and `previous_reference` for its exact pre-pack input.

To compare files in matching order, group each changed `corners[i]` by `chart_ids[floor(i/3)]`. Pair each atlas with [its own reference](../revisions.md#reuse-and-rebake) for checks and masks.

If `reuse:"stable"` returns `FULL_REPACK_REQUIRED`, read the reason. Choose `"occupancy"` to allow a full search. Explicit pins still apply.

[All features](../usage.md) · [Find moved charts and rebake candidates](layout_changes.md) · [Lock absolute chart coordinates](pinned_charts.md) · [Fit charts into one atlas](pack.md)
