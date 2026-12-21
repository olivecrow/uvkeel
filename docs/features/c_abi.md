# Call the native library from C or C++

The Windows x64 DLL fills caller-owned buffers for unwrap, map, pack and validation.

Build the [C example](../../examples/validate.c) with the [header](../../include/uv_tools.h) and matching import library. Keep the DLL beside the caller. Check `uv_tools_version() == 0x00010002u` before sharing buffers.

Expect `triangle check 0`. The [overlay job](overlay.md) runs in the CLI. It adds no DLL entry points or image dependencies to the C ABI. A successful function call can still report UV violations. See [C buffers and statuses](../integration.md#c-buffer-reference).

The legacy `uv_tools_unwrap` accepts 0 (auto), 1 (seams) and 2 (planar). The indexed `uv_tools_map` supports mode 3 (manual) for unwrap mapping. Both [map](map.md) and [unwrap](unwrap.md) support `mode:"manual"` in the CLI. Saved [align](align.md) jobs need no C extension.

[All features](../usage.md) · [Call the UV algorithms in Rust](rust.md) · [Read per-corner UV coordinates](corner_uvs.md)
