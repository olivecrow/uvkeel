# Verify a saved atlas

Checks atlas bounds, overlap, collapsed faces and pixel gaps.

After [packing the two charts](pack.md), run `uvkeel check --request examples/agent/check.json --json`. Expect exit 0, `passed:true` and `result.complete:true`. The check writes nothing. Repeat the pack margins because `check` defaults to zero padding.

Exit 3 reports violations. `CHECK_INCOMPLETE` gives no verdict. Recheck rounded exports. A flipped triangle inside the tile can pass `check`. Use `quality` for flips and distortion.

[All features](../usage.md) · [Verify placement against the original charts](layout_check.md) · [Set the outer atlas margin](border_px.md) · [Check UVs within each chart](quality.md)
