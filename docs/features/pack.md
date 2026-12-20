# Fit charts into one atlas

Fits whole charts into one 0–1 atlas with pixel gaps. Writes charts.json.

Run `uvkeel pack --request examples/agent/pack.json --json`. The example fits two charts in 512 × 512 pixels. Read `result.fill_percent` and the channel. Read the size and Float32 coordinates from the saved [charts file](../cli.md#input-files).

Each chart keeps its shape. The example caps attempts for speed. For a [fill goal](cpu.md), set `target_percent` and `max_seconds` with `max_attempts:0`. Verify the saved charts using the matching check job and the same 4 px padding.

For a filled group diagram, enable [layout.svg](layout_svg.md). To see the stored atlas over a PNG, pass the output charts to [overlay](overlay.md) without packing again.

[All features](../usage.md) · [Verify a saved atlas](check.md) · [Arrange charts as a group](pack_groups.md) · [Repack changes around an existing layout](layout_reuse.md)
