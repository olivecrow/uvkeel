# Check UVs within each chart

Finds flips, collapsed faces and overlap per chart. Add a mesh for distortion.

Run `uvkeel quality --request examples/agent/revision/quality.json --json`. The example deliberately returns exit 3 and `problem_charts:[7]`. The peak axis ratio is about 1.69 against the default limit of 1.5.

Read `space` to confirm local or normalized coordinates. Both can pass. `overlaps` counts triangle pairs within charts. Overlap between separate charts is allowed.

Check `surface_measured` before reading distortion. Inspect `summary.collapsed` and `summary.flipped` separately. A collapsed face has no axis ratio. A flipped face can have a ratio of 1. Recheck after edits. Use `check` for atlas spacing.

[All features](../usage.md) · [Read distortion by surface area](chart_quality.md) · [Reduce distortion in existing UVs](relax.md) · [Verify a saved atlas](check.md)
