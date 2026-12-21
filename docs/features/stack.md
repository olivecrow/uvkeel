# Match congruent islands

Stack complete identical or mirrored charts while keeping distinct chart IDs.

Run `uvkeel align --request examples/agent/align/stack.json --json`. The [example](../../examples/agent/align/stack.json) moves chart 42 onto 7. Expect `intentional_stacks:1` and `other_overlaps:0`. Checking the result as a unique atlas still reports overlap and exit 3.

Choose `stack:"identical"` for rigid correspondence or `"mirrored"` for opposite winding. The default is `"none"`. The matcher compares complete triangulations and boundary edges with bounded candidate searches. A zero count means no match was applied. The first matching chart in face order is the representative. Only matched copies are omitted from this edit's additional overlap count. A duplicated position alone does not establish intent. Separate local charts have no common atlas to check.

The output keeps independent IDs. Stack intent is a result of this operation and never disables [atlas checks](check.md). Preserve that report for downstream review. Use a separate layout for unique coverage.

[All features](../usage.md) · [Map](map.md) · [Align](align.md) · [Transforms](chart_transforms.md)
