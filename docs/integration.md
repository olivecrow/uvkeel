# Integrating UVKeel

[Atlas example](../examples/atlas.rs) · [Indexed mapping](../examples/manual_seam.rs) · [C header](../include/uv_tools.h)

## Build or consume

The library package is `uv-tools` with crate name `uv_tools`. The [standalone CLI](cli.md) is a separate package. The beta was checked with Rust 1.94.1 on x86-64 Windows MSVC. In the repository root use

```sh
cargo build --locked --release -p uv-tools
cargo test --locked --release -p uv-tools
cargo run --release --locked --example manual_seam
```

The last example cuts a square on its diagonal, requires two charts and checks a 256 px edge on a rectangular target. It exits silently on success. For the PowerShell distribution helper, specify `.\build.ps1 -OutputDirectory .\dist`. Without an override it writes the DLL and notices to `dist/windows-x86_64` within the checkout. The helper also runs Clippy and the existing tests.

For a binary integration, compile against `include/uv_tools.h`, link `uv_tools.dll.lib` and keep `uv_tools.dll` beside your executable. Both binaries are at the ZIP root or in `target/release` after a source build. Check `uv_tools_version() == 0x00010002u` before allocating buffers. This code identifies the ABI. The CLI version and agent interface version are independent.

## From mesh to atlas

1. **Keep the final triangle order.** Pass three corners per triangle with finite coordinates. Adjacent faces can share an edge when their endpoint positions and tags match exactly and the directed edges are opposite. Split material or index boundaries deliberately. Set unused tags to zero.
2. **Choose a starting point.** `unwrapping::unwrap` returns local chart coordinates. Auto uses a 65° default split angle. Seams starts from the original UV boundaries and can subdivide further. Planar projects connected coplanar triangles. Manual leaves angle cuts to the caller. Use `mapping::map` for explicit edges and indexed geometry. Its normalized UVs may still overlap or extend outside the tile. See [projection choices](cli.md#choose-a-mapping-method).
3. **Group by triangle chart ID.** Keep each chart’s first corner as its origin and use a positive relative weight. For pre-existing islands, start here. Chart-local coordinates may overlap before packing.
4. **Pack in pixels.** `packing::pack` returns placements in input order. Defaults are a 2048² tile, 4 px margin, automatic alignment, seed 37, four workers and a five-second search budget. Completing a proposal and validating it can extend elapsed time. For comparisons, fix the input order, seed and worker count, set a positive attempt limit and leave time for completion.
5. **Check the stored values.** Convert using `Placement::to_uv`, round to the target format, then multiply by the atlas dimensions before `validation::validate`. Compare the same layout your renderer receives.

The validator treats a shared edge or point differently from a positive-area overlap. Padding applies across islands and at the border. A truncated audit cannot establish validity. Use `is_valid()` or check all four violation counts and the `incomplete` flag. A test for uniquely owned bake texels should exclude intentional stacks or handle them as separate sets.

## Local edits and layout reuse

Use these Rust entry points with a cancellation token. The [job examples](revisions.md) use the same algorithms. The C ABI is unchanged.

- `quality::measure` takes UV triangles and optional matching 3D triples. Check `incomplete` before reading samples. Use `Quality::distribution` on face indices for physical area weighting.
- [`selection::Index`](../src/selection.rs) takes positions, indices, chart IDs, UV corners and optional weld groups. Reuse the index for `shared` lookups and `select` with `Options::include_shared`. `Selection::corners` includes every occurrence of the selected UV vertices or edge endpoints.
- `unwrapping::relax::vertex_locks` takes the same chart, options and cancellation token as `relax_chart`. Index `vertices` with `faces[triangle][corner]` to read every lock, `is_fixed()` and `soft`. The CLI retains the source of pin and seam masks for [more detailed reasons](revisions.md#inspect-vertex-locks).
- `unwrapping::relax::relax_chart` consumes a single chart in local units or pixels. Pass position IDs, weld groups and masks with each face. Mark any material edges shared with other charts in the seam mask if their positions must stay fixed. Keep the input when `points` is absent. Check the combined atlas after any normalized edit.
- `packing::reuse_layout` takes `Option<Previous>` in current chart order. A missing entry marks a new chart. Previous stored points use pixels. Inspect the returned geometry against the original group rules.
- [`overlay::edge_mask`](../src/overlay.rs) takes normalized UV pairs, chart IDs, optional weld IDs, [width, height], stroke width, `Edges::Boundary` or `Edges::All`, and a cancellation token. `Ok(Some(bytes))` contains one coverage byte per pixel, top row first. `Ok(None)` means the sample budget ran out. The [CLI](features/overlay.md) handles PNG decoding, compositing and encoding. The C interface stays at 0x00010002.
- `regions::coverage`, `regions::texel_neighbors`, `regions::major_axis` and `packing::fit_similarity` provide geometry for a saved atlas. The CLI adds file identities, surface labels and revision reports.

## Indexed mapping

Supply positions in meters, triangle indices, optional per-vertex source and destination UVs, per-face slots and selection, and explicit pairs of local vertex indices for cut edges. Edit mode needs source UVs. Preserve destination UVs for unselected faces. Use a split vertex where the input needs two UVs for one position.

[MapOptions](../src/mapping/mod.rs) covers unwrap, plane, coplanar patches (`faces`), box, cylindrical, spherical, strip and edit modes. Use `Topology::new` and `map_topology` when the same mesh is edited repeatedly. Rebuild topology when weld, seam, slot, input scale or normal-threshold decisions change. `map_batch` accepts up to 128 meshes. Indexing is local to each mesh except for the shared active-edge selection, which uses concatenated vertex indices.

Use `mapping::align_charts` on saved corner arrays and sparse chart IDs. Supply −1 for all faces of each untouched chart. Normalized input uses the stored dimensions, local input uses unit dimensions. `mapping::place_charts` translates chart anchors after editing. The CLI adds [file and revision checks](features/align.md). `MapResult.stacked_charts` records matched copies.

## C buffer reference

The ABI stays at 0x00010002. The older `uv_tools_unwrap` mode accepts 0–2 only. Indexed `uv_tools_map` additionally accepts 3 for manual unwrap. Saved chart jobs remain in the CLI and Rust.

Use native MSVC layout with 8-byte `size_t`, 32-bit integer flags and 64-bit doubles. The caller owns every buffer. Keep contiguous allocations aligned, alive and disjoint during a call. Capacities count scalar elements. Check every status before reading outputs.

| Function | Inputs | Outputs |
| --- | --- | --- |
| `uv_tools_unwrap` | N corners, 5N doubles in XYZUV order, 2N integer tags in index/slot order | 2N doubles, N/3 chart IDs and one stats record |
| `uv_tools_map` | 1–128 input descriptors, 3V positions, N indices and 2E indices for E explicit seams per mesh | 2N UV components, N/3 chart IDs, N group IDs and stats across the batch |
| `uv_tools_pack` | C positive triangle-list corner counts, C weights and 2N coordinates grouped by chart | C placements, stats and optional history |
| `uv_tools_validate` | T triangles, 6T pixel coordinates and T chart IDs | Summary, optional conflict examples and optional T face flags |

Set the three mapping `struct_size` fields with `sizeof`. On Windows x64 they are 336, 80 and 48 bytes for config, input and output respectively. Set both active-edge elements to `UINT32_MAX` for automatic selection. Consult [the ABI defaults](../src/ffi.rs) before filling the remaining fields. A zeroed mapping config is insufficient.

Pass a null cancellation token, or create one with `uv_tools_token_create`. You may call `uv_tools_token_cancel` from another thread. Release it once with `uv_tools_token_release` after all calls have returned. The [validation example](../examples/validate.c) distinguishes status 0 from a clean audit.

| Status | Meaning |
| --- | --- |
| 0 | Call completed. Inspect the returned summary. |
| 1–2 | Invalid input or cancellation |
| 3–5 | No verified layout, degenerate geometry or worker setup failure |
| 6–8 | Strip rejection, invalid active edge or trim outside its bounds |
| 99 | Internal panic caught at the ABI boundary |

## Local benchmark fixtures

[uv_bench](../examples/uv_bench.rs) reads developer fixtures in little-endian order. It does not import OBJ or GLB files.

- `.mesh` has five float32 values per corner, ordered X, Y, Z, U, V. Supply a triangle list without a header.
- `.uv` starts with a uint32 chart count. Each chart contains a uint32 corner count, a float64 weight and a float64 pair for each corner.

```sh
cargo run --release --locked --example uv_bench -- input.uv 5 12 5
cargo run --release --locked --example uv_bench -- input.mesh 65 auto 5
cargo run --release --locked --example uv_bench -- --map input.mesh 65 auto 5
```

For a host exchanging meshes, preserve a map from each output corner to the source triangle corner. The host adapts any file manifest to these buffers and writes the result back. UVKeel has no dependency on a particular scene format.

## Constrained packing in Rust

Call `packing::pack_constrained(charts, &options, border_px, &groups, token)`. Each `PackGroup.charts` lists zero-based indices into `charts`. The [CLI](cli.md#group-packing) translates stable file IDs into these indices. The returned placements use the original order and each chart’s original first corner. Source weights multiply `density_scale`. Use equal weights for `GroupLayout::Preserve` and weight one for absolute pins in destination pixels. Set rotation explicitly when constructing a group. Rust's group default is fixed. Unlisted charts inherit `options.rotation`.

For a second pass, call `packing::inspect_layout(source, stored, &options, border_px, &groups, token)` with stored corners converted back to pixels. Check every `ChartAudit::passed()` and run `validation::validate_with_border` for margins, bounds and intersections. Errors identify the group and chart indices when known. See the [executable tests](../tests/layout.rs).

The existing `pack` and `validate` calls keep a common padding and border. The C ABI remains 0x00010002. Use Rust or Keel v1 JSON jobs for group controls.
