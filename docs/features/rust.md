# Call the UV algorithms in Rust

Call uv_tools with mesh and UV buffers to get results in memory without launching the CLI.

From a source checkout, run `cargo run --release --locked --example atlas`. Expect 12 charts and zero validation violations after rounding.

Depend on package `uv-tools` and import `uv_tools`. Keep corner order and inspect the validation report. See [library entry points](../integration.md#from-mesh-to-atlas).

For [texture inspection](overlay.md), `overlay::edge_mask` returns top-down edge coverage from normalized corners. Run `cargo test --locked --release -p uvkeel --test agent overlay::` to check PNG output through the CLI.

Use [mapping::align_charts](../integration.md#indexed-mapping) to transform saved UVs with the same edit settings as map. Preserve the original ordered corner and weld arrays.

[All features](../usage.md) · [Call the native library from C or C++](c_abi.md) · [Read per-corner UV coordinates](corner_uvs.md)
