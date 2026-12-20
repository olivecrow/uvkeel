# Send one JSON request through stdin

Reads one request and returns one JSON reply. Paths start at the working directory.

After [the two-chart pack](pack.md), run `uvkeel check --request - --json` from the source root. Send the following line and close stdin.

```json
{"interface_version":1,"request_id":"audit","inputs":{"charts":"examples/agent/out/charts.json"},"params":{"padding_px":4}}
```

Expect `request_id:"audit"` and `passed:true`.

[All features](../usage.md) · [Run a job from a JSON file](file_jobs.md) · [Verify a saved atlas](check.md)
