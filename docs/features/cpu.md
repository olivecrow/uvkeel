# Limit the CPU packing search

Limit packing time, attempts and CPU workers. A fill target can stop the search early.

The small [example](../../examples/agent/pack.json) uses one worker and a 24-attempt cap. A large atlas can stop below its fill goal with that cap.

For a 75% goal with ten seconds of search time, use `{"target_percent":75,"max_seconds":10,"max_attempts":0}` in `params`. Zero removes the attempt cap. The target can stop the search early. Validation adds time.

Check `result.fill_percent` even after exit 0. For comparisons, keep the input, seed, worker count, dimensions and margins fixed.

[All features](../usage.md) · [Fit charts into one atlas](pack.md) · [Verify a saved atlas](check.md)
