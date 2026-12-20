# Verify placement against the original charts

Adding reference_charts to check verifies shape, rotation, density, alignment and pins.

After the [group pack](pack_groups.md), run `uvkeel check --request examples/agent/group-check.json --json`. Supply the original pack input as `inputs.reference_charts` and repeat the groups, rotation and integer margins.

Require `passed:true` and `result.constraints_passed:true`. `UV_PIN_MOVED` identifies a shifted pin. `UV_ALIGNMENT` indicates an arrangement violation.

[All features](../usage.md) · [Verify a saved atlas](check.md) · [Lock absolute chart coordinates](pinned_charts.md) · [Set the outer atlas margin](border_px.md)
