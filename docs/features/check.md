# Verify the final atlas

Check stored coordinates, overlap, collapse, bounds and spacing.

After the two-island pack run `uvkeel check --request examples/agent/check.json --json`. Expect exit 0 and `passed:true`. Exit 3 reports a completed rejection. Exit 1 with `CHECK_INCOMPLETE` gives no verdict. Recheck actual exported coordinates after rounding.

[All features](../usage.md) · [Pack an atlas](pack.md) · [Keep UV seams](corner_uvs.md)
