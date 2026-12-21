# Find moved charts and rebake candidates

Pack with history writes changes.json with displacement and affected UV rectangles.

In [reuse.json](../../examples/agent/revision/reuse.json), `changed_charts:[91]` flags a source change even though UVs stay put. Expect `moved_charts:0` and `affected_charts:1`.

Read `changes[].corner_displacement` for `mean_px` and `max_px`. `clear_px` and `rebake_px` are padded rectangles. They describe old and new UV coverage candidates. They do not direct a downstream tool to erase pixels or run a bake. Check actual coverage and dependencies separately. See [reuse and rebake](../revisions.md#reuse-and-rebake).

[All features](../usage.md) · [Repack changes around an existing layout](layout_reuse.md) · [Export the pixels covered by each chart](regions.md) · [Decode chart masks and neighbors](uv_regions.md)
