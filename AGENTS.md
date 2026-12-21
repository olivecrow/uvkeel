# UVKeel repository instructions

## Quick start

[Feature index](docs/usage.md) · [File formats](docs/cli.md) · [Build or download](README.md) · [Library](docs/integration.md)

Run discovery once per build. Require `interface_version:1` and your job in `operations`.

```sh
uvkeel describe --json
uvkeel describe map --schema --json
uvkeel describe --feature align --json
uvkeel align --request examples/agent/align/align.json --json
```

The example keeps chart 91 fixed and writes `examples/agent/out/align/align/charts.json`. Run `examples/agent/pack.json` in a separate fresh example copy. It writes to the parent `out` directory and rejects an existing destination.

Use `uvkeel <op> --request job.json --json`. Resolve paths beside the job file, or from the working directory for [stdin](docs/features/stdin.md). Choose a new `output_dir` for writes. Follow `artifacts` and `keel_result.json`.

| Goal | Start here |
| --- | --- |
| Generate coordinates | [unwrap](docs/features/unwrap.md) for local charts or [map](docs/features/map.md) for normalized projection and edits |
| Move existing islands | [align](docs/features/align.md) directly with chart IDs. [Rotate, scale, flip or offset](docs/features/chart_transforms.md) without packing. |
| Improve distortion | [quality](docs/features/quality.md) → [relax](docs/features/relax.md) → quality. [Worked example](docs/revisions.md) |
| Fit a unique atlas | [pack](docs/features/pack.md) → [check](docs/features/check.md). Repeat both pixel margins and [group rules](docs/features/pack_groups.md). |
| Inspect existing UVs | [overlay](docs/features/overlay.md) on a PNG. [regions](docs/features/regions.md) reports UV coverage. |

Before custom packing, try one representative set at the delivery dimensions. Keep the approved triangle order. Align grain, scale charts by exposure and preserve relative sizes. Check islands, gaps and borders on the saved coordinates. Verify effective density and appearance at the intended mip.

Use [shared](docs/features/shared.md) for ambiguous seams, [select](docs/features/select.md) for specific elements and [vertex_locks](docs/features/vertex_locks.md) to explain blocked relaxation. Whole-chart edits need none of these calls.

Exit 0 means success. For audits also require `passed:true`. Exit 3 reports a completed rejection. Exit 2 means invalid input. Exit 1 means execution or an audit could not finish. Inspect `error.code` or `diagnostics`.

## Shared rules for WorldYard and the Keel tools

1. **Develop on `development`. Release from `main`.** Apply this by default, including documentation, tests and commits. Check the branch and working tree before editing and again before committing. Track `origin/development` if available. If neither exists, create `development` from the intended base, normally `main`. Preserve staged, unstaged and untracked work. Never force a switch. Reserve promotion to `main`, release builds for distribution, tagging and publishing for an explicit release request.
2. **Use Rust and Keel v1.** PolyKeel, UVKeel and BakeKeel implement their core and CLI in Rust. Keep `describe --json`, operation schemas, `<op> --request FILE|- --json`, read-only `check`, UTF-8 responses, request IDs and exits 0 (success), 1 (execution or incomplete check), 2 (invalid request), 3 (completed rejection) consistent. Extend discovery additively. Keep optional bindings compatible.
3. **Target Windows, macOS and Linux.** Keep the CLI and core portable. Isolate platform-specific code and optional acceleration, provide a usable baseline and document prerequisites. Report build, execution and hardware evidence per target. List untested targets explicitly.
4. **Keep Keel headless.** Provide no GUI, hidden window or interactive prompt. Offscreen renders and file previews are valid outputs.
5. **Use the terminal directly.** None of the four products ships or requires an MCP server. Keep commands local and noninteractive. An optional caller-owned stdio session may supplement one-shot jobs. WorldYard is a portable skill and may use an existing external bridge when available.
6. **Document each feature.** Give each operation or capability its own task guide, a short example, prerequisites, expected result and checks. Maintain a separate categorized index, links to related features and a path back. Keep discovery, embedded guides, examples and packaged files in sync. Check links and examples after changes.
7. **Distribute without an installer.** Document a terminal download, verification and first use from a clean directory. Publish portable Keel archives with checksums per supported target. Keep WorldYard installable by copying the skill from an authorized checkout. Require no project-specific path or global installation.
8. **Keep all four independent.** No sibling checkout, binary, private guide, engine or running service is a required dependency. Test standalone jobs with neutral inputs. Keep file exchange optional. Without PolyKeel, WorldYard can model with Blender (including external Blender MCP), Three.js or another modeler. Without BakeKeel use a capable baker such as TextureCraft or Substance Painter. Without UVKeel use Blender, Three.js with suitable UV tooling or another UV author. Verify the same deliverables and disclose missing coverage.
9. **Use current development builds.** For WorldYard and Keel development, examples and integration tests, use each selected tool’s latest local `development` tree, including pending edits, additions and removals. Rebuild changed inputs and verify the binary, matching SDK where applicable and `describe --json`. Honor explicit pins and preserve active jobs. Report unavailable builds instead of silently using a release. Keep WorldYard guidance in sync and release evidence separate. Never publish private material.

## Product boundaries

- WorldYard supplies production guidance. PolyKeel owns geometry authoring and geometry inspection. UVKeel owns UV creation, projection, alignment, editing, relaxation, packing and UV inspection. BakeKeel bakes mesh maps before texturing. Exchange files optionally. Never require a sibling tool.
- Read meshes, face order, material labels, textures, UVs, selections and constraints as immutable inputs. Write only UV data and attachments, selections, UV metrics, coverage and change reports, inspection previews and job manifests to fresh locations. A preview can draw UV lines on a copy. Keep the original pixels outside the strokes. Keep check read-only.
- Decline geometry edits, mesh-map baking, texture painting or synthesis, interactive viewers, installers and MCP endpoints. A request to add a feature must identify the UV task, affected data and verifiable UV result. Keep file adapters narrow. Move work outside this boundary to the appropriate independent workflow.
- Before changing an interface, inspect current callers and preserve compatible reads and existing jobs. Document any migration. Recheck discovery, schemas, embedded help, packaged examples and notices together. Exercise errors and successful jobs in isolation. Verify source bytes, chart IDs, corner and group order, pins, locks, selection scope, rounded packing quality and ABI stability. For overlays compare two colors on identical UVs and a non-square texture, including clipped edges, unmarked pixels and repeatability.

## Working in UVKeel

See the [feature index](docs/usage.md). Build with `cargo build --locked --release -p uvkeel`. Run `cargo test --locked --release --workspace` and check the CLI from a fresh directory. Keep existing UV edits and untracked files when creating or switching to `development`. Preserve the public C ABI, mesh order and chart identity. Keep DLL distribution opt-in and independent of Unity.
