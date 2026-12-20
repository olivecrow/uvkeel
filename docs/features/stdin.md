# Read a request from stdin

Send one request and close the stream.

From the package root after packing, send `{"interface_version":1,"request_id":"audit","inputs":{"charts":"examples/agent/out/charts.json"},"params":{"padding_px":4}}` to `uvkeel check --request - --json`. Require the same request ID and a true verdict. Paths start at the working directory.

[All features](../usage.md) · [Run file jobs](file_jobs.md) · [Verify the final atlas](check.md)
