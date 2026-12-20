# Run a job from a JSON file

Paths start beside the job file. Writes go to a new folder with a keel_result.json manifest.

Run `uvkeel pack --request examples/agent/pack.json --json` from the source root. The job reads `two.json` beside the request. Its destination is `examples/agent/out/`.

For `work/job.json`, `output_dir:"edit"` writes to `work/edit`. With stdin, `edit` starts in the working directory. For restricted writes, specify an absolute path inside the allowed folder. Reusing a folder returns `OUTPUT_EXISTS`.

[All features](../usage.md) · [Send one JSON request through stdin](stdin.md) · [Fit charts into one atlas](pack.md)
