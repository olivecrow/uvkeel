# Lock absolute chart coordinates

Pack keeps pinned charts at their original UVs and places other charts around them.

Use `layout:"pinned"`, `rotation:"fixed"`, unit density and no scale cap. Keep the original resolution. A fixed rotation alone still allows translation and scaling.

Run `uvkeel pack --request examples/agent/placement/pinned.json --json` followed by `uvkeel check --request examples/agent/placement/check.json --json`. Expect two pinned charts and `moved_pins:0`.

[All features](../usage.md) · [Arrange charts as a group](pack_groups.md) · [Verify placement against the original charts](layout_check.md) · [Repack changes around an existing layout](layout_reuse.md)
