# UVKeel quick start

[Feature index](docs/usage.md) · [File formats](docs/cli.md) · [Build or download](README.md) · [Library](docs/integration.md)

Run discovery once per build. Require `interface_version:1` and your job in `operations`. The development build has features missing from older packages.

```sh
uvkeel describe --json
uvkeel describe map --schema --json
uvkeel describe --feature align --json
uvkeel align --request examples/agent/align/align.json --json
```

The example aligns two panels, keeps chart 91 fixed and writes `examples/agent/out/align/align/charts.json`. For any job use `uvkeel <op> --request job.json --json`. Relative paths start beside the job file. For [stdin](docs/features/stdin.md) use `-` and the working directory. Choose a new `output_dir` for writes. Follow `artifacts` and `keel_result.json`.

| Goal | Start here |
| --- | --- |
| Generate coordinates | [unwrap](docs/features/unwrap.md) for local charts or [map](docs/features/map.md) for normalized projection and edits |
| Move existing islands | [align](docs/features/align.md) directly with chart IDs. [Rotate, scale, flip or offset](docs/features/chart_transforms.md) without packing. |
| Improve distortion | [quality](docs/features/quality.md) → [relax](docs/features/relax.md) → quality. [Worked example](docs/revisions.md) |
| Fit a unique atlas | [pack](docs/features/pack.md) → [check](docs/features/check.md). Repeat both pixel margins and [group rules](docs/features/pack_groups.md). |
| Inspect existing UVs | [overlay](docs/features/overlay.md) on a PNG. [regions](docs/features/regions.md) reports UV coverage. |

Use [shared](docs/features/shared.md) for ambiguous seams, [select](docs/features/select.md) for specific elements and [vertex_locks](docs/features/vertex_locks.md) to explain blocked relaxation. Whole-chart edits need none of these calls.

Exit 0 means success. For audits also require `passed:true`. Exit 3 reports a completed rejection. Exit 2 means invalid input. Exit 1 means execution or an audit could not finish. Inspect `error.code` or `diagnostics`.
