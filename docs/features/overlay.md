# Inspect UV lines on a texture

Draws saved UV edges on a copy of a PNG without repacking.

Use a development build with `overlay` in `uvkeel describe --json`. From the package root with a fresh examples folder, run

```sh
uvkeel describe overlay --schema --json
uvkeel overlay --request examples/agent/overlay/cyan.json --json
uvkeel overlay --request examples/agent/overlay/pink.json --json
```

The [cyan](../../examples/agent/overlay/cyan.json) and [pink](../../examples/agent/overlay/pink.json) jobs use the same [fabric texture](../../examples/agent/overlay/fabric.png) and [two charts](../../examples/agent/overlay/charts.json). No other job is required. Inspect `examples/agent/out/overlay/{cyan,pink}/overlay.png`. Both images should show the same rectangle and triangle in different colors. The rectangle spans x = 32–288 and y = 40–280 in a 512 × 320 image. At zero-based pixel (32, 100) expect the selected color. At (160, 160) expect untouched fabric, including over the shared diagonal.

## Use your files

Save this request beside a static PNG and a triangulated OBJ with face UVs. Run `uvkeel overlay --request job.json --json`.

```json
{
  "interface_version": 1,
  "request_id": "seam-review",
  "inputs": {"texture": "color.png", "mesh": "panel.obj"},
  "params": {"uv_channel": "uv0", "line_color": "#FFCC00", "line_width_px": 3, "opacity": 0.75, "edges": "all"},
  "output_dir": "review"
}
```

- Supply `texture` and exactly one UV source. Use `charts` for normalized uv_charts v1 at the exact PNG dimensions. Keep any bound source companions. Local coordinates have no tile placement. Use `mesh` for a triangulated OBJ or v1 handoff with stored UVs. Bare OBJ uses `uv0`. Optionally supply `inputs.chart_ids` with a mesh, one nonnegative ID per triangle. Otherwise islands are inferred as in [check](check.md). Use `params.uv_channel` to verify the channel.
- The PNG sets the output size. UV (0, 0) is bottom left. U goes right, V goes up. In top-down PNG coordinates a point maps to (U × width, (1 − V) × height). Pixels are sampled at half-integers. Strokes have round ends and a one-pixel antialias transition. Edges on the tile border show the inside portion. Outside corners produce a warning. Segments clip to the tile without wrapping. A fully invisible layout fails with `NO_VISIBLE_EDGES`.
- `edges` defaults to `boundary`. A shared edge inside one chart is omitted when its exact UV endpoints and any weld IDs match and faces lie on both sides. Different chart IDs and split welds retain their seams. Use `all` to include triangle edges.
- `line_color` is six hexadecimal digits after # (default `#00FFFF`). `line_width_px` is an integer from 1 to 64 (default 2). `opacity` is 0–1 (default 1). At zero the output preserves all decoded pixels. The strongest stroke coverage at each pixel is blended once using source-over in stored sample values. Unmarked RGBA pixels stay identical, including hidden RGB.
- Use a static grayscale, indexed, RGB or RGBA PNG up to 8 bits per channel. The inspection copy is RGBA8. Profiles and other ancillary metadata are omitted. The file is for inspecting alignment. Keep the original for production.

## Verify the result

Use a new `output_dir`. Exit 0 returns `passed:null`, a `uv_overlay` artifact and `keel_result.json`. Compare `result.uv_revision`, `resolution_px`, `charts`, `triangles`, `outside_corners` and `covered_pixels` (before opacity) across colors. Only the style and resulting strokes should differ. Repeat with a fresh destination to compare PNG bytes on the same build.

Exit 2 covers malformed requests, `OUTPUT_EXISTS`, `RESOLUTION_MISMATCH`, `UNSUPPORTED_TEXTURE` (including JPEG, APNG and 16-bit PNG), `INVALID_TEXTURE` and `TEXTURE_TOO_LARGE`. Limits are 32,768 px per side, 67,108,864 pixels and absolute UV values up to 1,000,000. If the raster exceeds 256 million candidate samples, exit 1 reports `OVERLAY_INCOMPLETE`. Reduce width or use boundaries. No partial preview is published.

Use [check](check.md) for a spacing and overlap verdict and [quality](quality.md) for flips and distortion. [Pack's layout.svg](layout_svg.md) shows filled group colors when creating an atlas. Use overlay directly to inspect an existing atlas without changing placement.

[All features](../usage.md) · [Corner order](corner_uvs.md) · [File jobs](file_jobs.md) · [Rust](rust.md)
