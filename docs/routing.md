# Reading /routing

The command displays recent observations for the active Astra thread. It issues no requests. The warning **🔴 Luna suspected** is a heuristic based on client-visible metadata. It cannot verify the weights or deployment that produced a response.

An explicit Luna label in a response model header or, if that header is absent, in `response.model`, triggers a warning. A second rule looks for two consecutive comparable responses labelled Astra that omit both buffering headers after at least two paired observations on the same transport. When only the payload identifies Astra, the second rule also requires a nonempty metadata header map in a response metadata event. A missing event cannot establish that the headers disappeared. A normal observation clears the alert. Missing metadata, a warm-up socket and an isolated upgrade do not trigger it. A faster-model value naming Luna is a retry hint and does not by itself cause an alert.

| Field | Interpretation |
|---|---|
| HTTP, SSE | Headers of the HTTP response and any model metadata in the event stream |
| Upgrade | HTTP 101 metadata, separate from individual responses |
| WS new, WS+ | New or reused socket. Header values are aggregated within one response |
| enabled / faster | Value class of the buffering flag and recognized fallback model slug |
| header / response.model | Server label and payload label. Either may reflect an alias |
| First text / rate | Elapsed ms to first output text delta and output tokens divided by stream elapsed seconds |

Times are UTC. A dash means unavailable. A question mark denotes an unrecognized value. TTFT includes transport and scheduling time and excludes some setup. Throughput includes initial latency. Neither measurement is used to trigger an alert.

The engine recognizes versioned Astra and Luna slugs, bare family names and date or latest suffixes. Unknown values stay unknown. The upstream [header parser](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-api/src/safety_buffering.rs) distinguishes header presence from absence. The [event parser](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-api/src/sse/responses.rs) uses faster-model as a fallback if a buffering event omits retry_model. These semantics do not establish the [reported hypothesis](https://www.braintools.ru/article/40790).

## Privacy and process boundaries

The local cache under `%LOCALAPPDATA%/codex-fast` or `~/Library/Caches/codex-fast` allows a patched local app-server and TUI to exchange a small, bounded history. Files in routing-v2-* contain timing, classification and counters. They contain no prompt, generated text, raw headers, authentication data or raw session IDs. Hashing the thread key is pseudonymization. The files are local and unencrypted. Files older than one day are ignored. Close the processes and remove those directories to erase the history.

Other recent threads on the same machine, client version, CODEX_HOME, model and transport contribute an informational paired-header ratio. A shared login may change, so this ratio cannot classify a new session. A stock daemon, a different user or a remote machine may have no corresponding observations. Use `--no-daemon` for direct observation. A missing record cannot establish rotation.
