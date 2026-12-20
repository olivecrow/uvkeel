# UVKeel · agent quick start

[Feature index](docs/usage.md) · If `documentation` is advertised, run `uvkeel describe --features --json` or `uvkeel describe --feature check --json` offline.

Run `uvkeel describe --json` once per build. Read `uvkeel describe check --schema --json` only for unfamiliar options.

Save as `job.json` beside a triangulated OBJ with UVs.

```json
{"interface_version":1,"request_id":"uv-1","inputs":{"mesh":"model.obj"},"params":{"uv_channel":"uv0","resolution_px":[2048,2048],"padding_px":4}}
```

Run `uvkeel check --request job.json --json`. Require exit 0 and `passed:true`. Exit 3 means violations, 2 means fix the request, 1 means execution or validation could not finish. Read `error.code` or `diagnostics`.

`unwrap`, `map` and `pack` require a fresh `output_dir`. Follow `artifacts`. See [file formats and examples](docs/cli.md) as needed.
