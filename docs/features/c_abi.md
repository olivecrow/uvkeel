# Call the C ABI

Use the optional Windows native library with a matching header.

Build the [C example](../../examples/validate.c) with the [header](../../include/uv_tools.h) and matching import library. Check `uv_tools_version() == 0x00010002u` before sharing buffers. Expect triangle check 0. See [C buffer requirements](../integration.md#c-buffer-reference).

[All features](../usage.md) · [Call the Rust library](rust.md) · [Keep UV seams](corner_uvs.md)
