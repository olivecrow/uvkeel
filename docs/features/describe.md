# Discover the installed commands and options

Lists jobs and options. Each job schema shows inputs, defaults, outputs and file writes.

Run `uvkeel describe --json`. Require `interface_version:1` and the operation in `operations`. Run `uvkeel describe pack --schema --json` to see its request, result and effects.

If `documentation` exists, `uvkeel describe --features --json` lists guides by kind. Read one with `uvkeel describe --feature pack --json`. These lookups work offline.

[All features](../usage.md) · [Run a job from a JSON file](file_jobs.md) · [Send one JSON request through stdin](stdin.md)
