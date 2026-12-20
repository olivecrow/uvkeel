# UVKeel feature index

Choose a task below. Use `uvkeel describe --json` to check the installed build. Only names in `operations` are one-shot jobs. Use the matching source build for development features. A published archive can have fewer capabilities.

```sh
uvkeel describe --features --json
uvkeel describe --feature check --json
uvkeel describe check --schema --json
```

The first two commands require `documentation` in discovery. They work offline with just the binary. The third returns the request and result schemas.

[Quick start](../AGENT.md) · [Build and download](../README.md) · [File formats](cli.md)

## Terminal and data

- [`describe`](features/describe.md) — Read the capability list and fetch individual schemas.
- [`file_jobs`](features/file_jobs.md) — Supply a UTF-8 request and keep large buffers on disk.
- [`stdin`](features/stdin.md) — Send one request and close the stream.
- [`cpu`](features/cpu.md) — Control how long the packer searches without a graphics device.
- [`corner_uvs`](features/corner_uvs.md) — Associate each triangle with three ordered UV corners.
- [`uv_attachment`](features/uv_attachment.md) — Carry part identity and ordered corners through a handoff.

## Generate and measure

- [`unwrap`](features/unwrap.md) — Generate chart-local coordinates before global packing.
- [`map`](features/map.md) — Choose a mapping method and explicit seam constraints.

## Layout and margins

- [`pack`](features/pack.md) — Place islands and write normalized Float32 coordinates.
- [`check`](features/check.md) — Check stored coordinates, overlap, collapse, bounds and spacing.

## Library interfaces

- [`rust`](features/rust.md) — Use the CPU library without starting a CLI process.
- [`c_abi`](features/c_abi.md) — Use the optional Windows native library with a matching header.
