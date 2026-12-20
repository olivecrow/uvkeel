# Run a job from a JSON file

Paths start beside the job file. Writes go to a new folder with a keel_result.json manifest.

Run `uvkeel pack --request examples/agent/pack.json --json` from the source root. The job reads `two.json` beside the request. Its destination is `examples/agent/out/`.

For `work/job.json`, `output_dir:"edit"` writes to `work/edit`. With stdin, `edit` starts in the working directory. For restricted writes, specify an absolute path inside the allowed folder. Reusing a folder returns `OUTPUT_EXISTS`.

Stdout lists each declared artifact by kind and path, including requested diagrams and UV change reports. The manifest retains full sizes and diagnostics. [Try a grouped pack](../../examples/agent/group-pack.json) and locate layout.svg in both lists.

[All features](../usage.md) · [Send one JSON request through stdin](stdin.md) · [Fit charts into one atlas](pack.md)
