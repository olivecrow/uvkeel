# Arrange charts as a group

Pack can arrange rows, columns or grids, move charts together, or fit them independently.

Run `uvkeel pack --request examples/agent/group-pack.json --json`. The [rules](../../examples/agent/groups.json) place charts 10, 20 and 30 left to right and halve the linear density of 51 and 57. Reuse the rules in `check`.

`rotation:"fixed"` holds orientation. `layout:"preserve"` moves and scales the set together. `layout:"pinned"` locks coordinates. See [the comparison](../cli.md#group-packing).

[All features](../usage.md) · [Lock absolute chart coordinates](pinned_charts.md) · [Preview packed groups in color](layout_svg.md) · [Verify placement against the original charts](layout_check.md)
