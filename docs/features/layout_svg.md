# Preview packed groups in color

Pack can add a color preview in layout.svg and placement metrics in layout.json.

Run [the grouped pack](../../examples/agent/group-pack.json) with `params.preview_svg:true`. Inspect the three group colors in `group-out/layout.svg` and look up chart rotation and scale in `layout.json`.

Look for `uv_layout_svg` and `layout.svg` in stdout artifacts and the manifest. The preview accompanies a real pack. Verify margins on the stored coordinates with `check`. The fixed group palette and solid background are unchanged.

To inspect the same UVs later, supply the saved `group-out/charts.json` and a matching 512 × 512 PNG to [overlay](overlay.md). Choose a new output directory and set `params.line_color` there. The [standalone example](../../examples/agent/overlay/cyan.json) uses its own charts and texture and skips packing.

[All features](../usage.md) · [Arrange charts as a group](pack_groups.md) · [Verify placement against the original charts](layout_check.md)
