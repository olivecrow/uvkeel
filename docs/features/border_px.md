# Set the outer atlas margin

Pack, check and regions use border_px at tile edges and padding_px between charts.

The [group pack](../../examples/agent/group-pack.json) and [group check](../../examples/agent/group-check.json) use `padding_px:8` and `border_px:4`. Expect at least 8 px between charts and 4 px to the tile edges.

Repeat both values in `pack`, `check` and [`regions`](regions.md). Padding defaults to 4 px in `pack` and 0 px in the other two. An omitted border takes the job’s padding. `regions` reads the size from the atlas. Omit `resolution_px`.

[All features](../usage.md) · [Fit charts into one atlas](pack.md) · [Verify a saved atlas](check.md)
