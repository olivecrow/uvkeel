# Return UVs to the source mesh

A mesh handoff adds uv_attachment.json for normalized UVs, with source part and corner IDs.

Use `inputs.mesh:"uv_handoff_export.json"` with its companion files. Choose `params.source_channel` for the input. For example, `map` with `params.uv_channel:"paint"` returns a bound paint channel.

The source mesh stays intact. Check `part_id`, `variant`, `corner_map` and source hashes before applying the attachment. Local `unwrap` output keeps the binding until a normalized write such as `pack`. See [input files](../cli.md#input-files).

[All features](../usage.md) · [Read per-corner UV coordinates](corner_uvs.md) · [Project a mesh or reuse its UVs](map.md) · [Fit charts into one atlas](pack.md)
