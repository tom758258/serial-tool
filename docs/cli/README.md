# Serial Tool CLI / Worker

This is the engineering and command-reference README for `crates/serial-tool-cli`. For a practical sequence of operations, use the [CLI User Guide](USER_GUIDE.md). For precise machine fields and lifecycle guarantees, use the [contracts](../contracts/); do not treat prose examples as replacements for the published schemas.

The `serial-tool` binary is the CLI and Worker entry point. CLI parsing, terminal presentation, Worker HTTP/JSONL, and output formatting are adapters over `serial-tool-core`; device I/O and sequence execution stay in Core.

## Development

From the root workspace:

```sh
cargo build -p serial-tool-cli --locked
cargo test -p serial-tool-cli --locked
cargo run -p serial-tool-cli -- --help
```

This README summarizes common flags, key defaults and ranges, and behavior limits; it is not exhaustive. Use `serial-tool <command> --help` for the complete flags and parameter defaults for each command. Run `serial-tool user-guide` for the bundled offline English guide, or `serial-tool user-guide --lang zh-TW` for Traditional Chinese. The guide opens in the default browser without an internet connection.

## Documentation and integration

- [CLI User Guide](USER_GUIDE.md): operator-facing procedures and troubleshooting.
- [Core README](../core/README.md): shared runtime and transport ownership.
- [Serial CLI JSON/JSONL Contract](../contracts/serial-cli-jsonl-contract.md): machine output and exit codes.
- [Serial Worker Contract](../contracts/serial-worker-contract.md): Worker commands, HTTP endpoints, streaming and lifecycle.
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md): exact v1 JSON shape and validation.
- [Serial Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md): integration boundary.
- [Common Worker Protocol](../contracts/common-worker-protocol.md): shared Worker contract.
- [Monorepo Layout](../architecture/monorepo-layout.md) and [AGENTS.md](../../AGENTS.md): ownership and validation rules.

## CLI usage

Run `cargo run -p serial-tool-cli -- <command>` from the workspace, or use the
`serial-tool` binary after building. The command examples in this README can
also be run in PowerShell. For example:

```sh
serial-tool manifest --json
serial-tool list-ports
serial-tool list-ports --json
serial-tool send --port COM4 --baud 115200 --text "STATUS?"
serial-tool send --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A"
serial-tool send --port COM4 --baud 115200 --file payload.bin
serial-tool send --port COM4 --baud 115200 --file payload.bin --dry-run --json
serial-tool receive --port COM4 --baud 115200 --max-bytes 256
serial-tool query --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A" --until-hex "0D 0A" --max-bytes 1024
serial-tool query --port COM4 --baud 115200 --text "STATUS?" --until-text "OK" --max-bytes 1024 --dry-run --json
serial-tool send --transport tcp --host 127.0.0.1 --tcp-port 5025 --hex "AA 55"
serial-tool query --transport tcp --host 127.0.0.1 --tcp-port 5025 --text "STATUS?" --until-text "OK"
```

- **Send:** `send` requires exactly one of `--text`, `--hex`, or `--file`. An empty payload is an input error (exit 2).
- **File input:** File input reads the entire nonempty file as raw bytes, without decoding, hex parsing, or line ending conversion. Missing or unreadable files are input errors (exit 2). File input uses the same TX machine fields as text and hex input.
- **Machine-output file echo:** With `send --file` and machine output (`--json` or `--format json|jsonl`), `tx_hex` contains the entire file as hex (two characters per byte). Avoid large or sensitive files in this form, or use Worker `send-file`, which does not echo the payload.
- **Dry-run:** Dry-run reads and validates the file without opening a port or TCP socket, and without DNS.
- **Query:** `query` requires exactly one of `--text` or `--hex` and exactly one of `--until-text` or `--until-hex`; it does not accept `--file`. An empty payload or empty delimiter is an input error (exit 2).
- **Text and hex:** Text uses UTF-8 bytes exactly as supplied and does not append CR or LF. Use hex for explicit control bytes. Raw bytes are authoritative; machine output represents them as lowercase hex without separators.

- **UART:** `--transport` defaults to `serial`; Serial `send`, `receive`, and `query` require `--port` and `--baud`. Line settings use `--data-bits`, `--parity`, `--stop-bits`, `--flow-control`, and `--timeout-ms` (see the table below).
- **TCP:** TCP requires `--transport tcp`, `--host`, and `--tcp-port`, without UART options. Use `--connect-timeout-ms` and `--io-timeout-ms` for its timeouts (see the table below).
- **Transport constraints:** Transport-only options cannot be mixed. TCP Live supports IPv4, IPv6, and hostnames; dry-run never resolves DNS.
- **Receive and dry-run:** `receive` performs one bounded read. Dry-run validates the plan without opening or checking the port.
- **Output:** Use `--format text|json|jsonl` (default `text`), or `--json` as an alias for `--format json`. `--json` and `--format` cannot be combined. See the [Serial CLI machine contract](../contracts/serial-cli-jsonl-contract.md) for event fields and exit codes.

Common parameter defaults and ranges are summarized below; this README is not an exhaustive parameter reference. Use `serial-tool <command> --help` for the complete flags for each command.

| Parameter | Applies to | Values, default, and range |
| --- | --- | --- |
| `--data-bits` | UART | `5..=8`; default `8` |
| `--parity` | UART | `none\|odd\|even`; default `none` |
| `--stop-bits` | UART | `1..=2`; default `1` |
| `--flow-control` | UART | `none\|software\|hardware`; default `none` |
| `--timeout-ms` | UART | Default `1000`; may be `0`, with the resulting timeout behavior left to the driver |
| `--tcp-port` | TCP live | `1..65535` |
| `--connect-timeout-ms` | TCP | Default `3000`; must be positive |
| `--io-timeout-ms` | TCP | Default `1000`; must be positive |
| `--max-bytes` | `receive`, `query` | Default `1024`; range `1..1048576` |
| `--control-port` | Worker | Default `0`, which selects an available local control port automatically |
| `max_bytes` | Worker `receive` / `query` (non-fixed) | Default `1024`; range `1..1048576` |
| `expected_bytes` | Worker `fixed` mode | Required; range `1..1048576` |
| `idle_gap_ms` | Worker `idle` mode | Required; positive, up to `4294967295` |
| `delimiter_hex` | Worker `receive` / `query` `delimiter` mode | Required; `1..=max_bytes` bytes |

UART/TCP connection flags apply to commands that accept connection settings; `sequence run` instead takes its UART line settings or TCP `io_timeout_ms` from the Sequence file (TCP `--connect-timeout-ms` remains a CLI option, as described under Sequences).

- **Scope:** `receive`, `query`, and `sequence run` accept `--rx-display hex|text|both` (default `hex`). RX remains raw bytes internally; `--rx-display` changes only human-readable text output.
- **Display modes:** `hex` uses spaced uppercase bytes, `text` uses lossy UTF-8 with control characters escaped, and `both` shows both.
- **Machine output:** JSON/JSONL machine output remains canonical lowercase hex regardless of `--rx-display`.

## Interactive CLI terminal

The human-interactive terminal keeps one COM or TCP connection open for continuous RX
and line-oriented manual TX:

```sh
serial-tool terminal --mode live --port COM4 --baud 115200
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
serial-tool terminal --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025
serial-tool terminal --transport tcp --mode simulate --simulation-profile-id loopback-v1
```

- **Mode, profile, and resources:** Live requires the selected transport's resource (serial `--port` and `--baud`, or TCP `--host` and `--tcp-port`) and forbids `--simulation-profile-id`. Simulate requires `--simulation-profile-id loopback-v1`; serial simulation still requires `--baud` but forbids `--port`, and TCP simulation forbids `--host` and `--tcp-port`.
- **Options:** It accepts the same transport settings as the one-shot commands, plus `--rx-display hex|text|both|stream|hex-stream` (default `hex`), `--tx-display hex|off` (default `hex`), `--tx-format text|hex` (default `text`), and `--line-ending none|lf|crlf` (default `none`).
- **Input:** Enter submits a line; only a trailing LF or CRLF from stdin is removed before applying the requested text line ending, so a lone CR at end of file (with no LF) is retained. In text format, an empty line with `--line-ending none` is invalid input, while `--line-ending lf` or `crlf` sends only that line ending. Hex sends exact bytes using the existing parser and ignores text line endings.
- **Errors and exit:** Invalid input is reported without ending the terminal. EOF or Ctrl+C gracefully disconnects; EOF allows a short 50 ms window for final monitor events, without waiting for a device response.
- **Machine interface:** Terminal has no JSON/JSONL output contract. Worker remains the machine persistent interface and uses its existing runtime.

- **Text and Stream:** Text is an escaped log presentation. Stream presents RX text without prefixes or event-boundary line breaks: LF creates a newline, CR is omitted, and other control characters remain escaped. Output is flushed even without LF.
- **Decoding:** CLI UTF-8 decoding remains lossy per RX event, so characters split across events may display replacement characters.
- **Output streams:** Stream uses stdout for RX and stderr for lifecycle messages, errors, and TX hex logs.
- **TX display:** `--tx-display off` only hides TX presentation; bytes are still sent.

For an RX-only capture, use:

```sh
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display stream --tx-display off > rx.txt
```

Hex Stream presents every RX byte as two uppercase hex digits, separated by
exactly one space across events, with no prefix, trailing space, or newline.
For example, events `AA 55` and `0D 0A` produce `AA 55 0D 0A`. It flushes each
RX event and routes lifecycle messages and TX logs to stderr, like Stream:

```sh
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display hex-stream --tx-display off > rx.hex
```

## CLI Auto TX

`auto-tx` keeps one Live or Simulation connection open, sends a fixed payload
periodically, and continues receiving RX until Ctrl+C:

```sh
serial-tool auto-tx --mode live --port COM4 --baud 115200 --text "STATUS?" --interval-ms 1000
serial-tool auto-tx --mode live --port COM4 --baud 115200 --hex "AA 55" --interval-ms 500
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --file payload.bin --interval-ms 1000
serial-tool auto-tx --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --hex "AA 55" --interval-ms 500
```

- **Mode:** Live requires the selected transport's resource and forbids `--simulation-profile-id`; Simulation requires `--simulation-profile-id loopback-v1` and forbids resource options.
- **Options:** The command accepts Terminal's connection settings, `--rx-display`, and `--tx-display` options.
- **Payload:** Exactly one of `--text`, `--hex`, or `--file` is required; payloads must be nonempty. Text and hex use the same exact-byte rules as `send`.
- **File snapshot:** File input is read once before connecting; changes to the file do not affect the running payload.
- **Interval:** `--interval-ms` is a required positive integer in milliseconds.

- **Scheduling:** Core's persistent runtime sends the first payload immediately and measures each subsequent interval from completion of the previous send and flush. It does not catch up missed intervals.
- **Stop and failures:** Ctrl+C stops periodic TX and disconnects; connection or device I/O failures exit 3 and release the connection.
- **Limits:** There is no stdin interaction, dry-run, or JSON/JSONL contract for `auto-tx`.

## Worker RX Streaming (optional)

The persistent Worker also supports opt-in full-duplex RX streaming using the
Common v3 Optional Streaming Extension:

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --streaming
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --streaming
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming
```

- **RX and TX:** Streaming starts with the Worker (`run_bound`) and reports raw incoming RX as JSONL `rx` events (`rx_hex` / `rx_bytes`). TX is performed through existing asynchronous `send` and `send-file` HTTP commands while RX continues.
- **Command limits:** `receive`, `query`, and `run-sequence` are available only without `--streaming`, and non-streaming Worker operation is unchanged.
- **Simulation:** In Streaming simulation, `loopback-v1` returns transmitted bytes promptly as `rx` events; they are not accumulated for a later read. The separate `periodic-rx-v1` profile autonomously generates an incrementing 4-byte big-endian counter every approximately 100 ms, without TX or TX echo; it is only valid for Streaming Simulation Workers.
- **Boundaries:** No orchestration buffer, replay, or device protocol decoding is added. See [Serial Worker Contract](../contracts/serial-worker-contract.md).

## Sequences

A Sequence JSON file keeps `sequence_version: 1` and uses
`transport.type/settings`. UART files contain the existing six serial line
settings; TCP files contain only `io_timeout_ms`. The former top-level
`serial` shape is not supported.

UART example:

```json
{
  "sequence_version": 1,
  "transport": {
    "type": "serial",
    "settings": { "baud_rate": 115200, "data_bits": 8, "parity": "none", "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000 }
  },
  "steps": [
    { "id": "send-frame", "type": "send_bytes", "hex": "0055aaff0d0a" },
    { "id": "read-frame", "type": "read_until", "delimiter_hex": "0d0a", "max_bytes": 64 }
  ]
}
```

TCP settings use `"transport": {"type":"tcp","settings":{"io_timeout_ms":1000}}`.
Neither format stores COM port, TCP host/port, connect timeout or execution mode.
Core, Desktop, CLI and Worker use the same Sequence transport format. For a
TCP Sequence run, `--connect-timeout-ms` is a CLI option (default 3000 ms and
must be positive, including in simulate mode, which accepts it even though no
connection is opened); it is distinct from `io_timeout_ms`, which comes from
the Sequence file. Serial Sequence runs forbid `--connect-timeout-ms`.

Save this as `sequence.json`, then use:

```sh
serial-tool sequence validate --file sequence.json
serial-tool sequence run --file sequence.json --mode live --port COM4
serial-tool sequence run --file sequence.json --mode simulate --simulation-profile-id loopback-v1 --json
# For a Sequence file whose transport type is tcp:
serial-tool sequence run --file tcp-sequence.json --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --connect-timeout-ms 3000
serial-tool sequence run --file tcp-sequence.json --transport tcp --mode simulate --simulation-profile-id loopback-v1
```

Validation performs no serial I/O, TCP socket connection or DNS lookup. A Sequence file does not store the port or
execution mode; choose those at runtime. Live forbids `--simulation-profile-id`
and requires the selected transport's resource (serial `--port`, or TCP
`--host` and `--tcp-port`); simulate requires
`--simulation-profile-id loopback-v1`, serial simulation forbids `--port`
(the UART settings, including baud rate, come from the Sequence file, so
`sequence run` has no `--baud` option), and TCP simulation forbids `--host`
and `--tcp-port`. See the
[Serial Sequence contract](../contracts/serial-sequence-contract.md) for the
complete format.

- **Path:** A `send_file` step uses an absolute local-disk path on the executing machine (on Windows, UNC/network-share paths are not accepted).
- **Execution:** It reads the file when the step runs, writes unchanged bytes in chunks of up to 4096 bytes each, and reports the initial file size and confirmed written bytes without storing the file payload in the TX Transcript.
- **Failure:** A missing, empty, or unreadable file fails the step and stops subsequent steps.

## Worker

Start a local Worker for an explicit COM or TCP client resource, or deterministic simulation:

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

- **Mode, profile, and resources:** Live requires the selected transport's resource (serial `--port` and `--baud`, or TCP `--host` and `--tcp-port`) and forbids `--simulation-profile-id`. Simulate requires `--simulation-profile-id loopback-v1` (or `periodic-rx-v1` with `--streaming`); serial simulation still requires `--baud` but forbids `--port`, and TCP simulation forbids `--host` and `--tcp-port`.
- **Protocol:** Worker implements Common v3.0 (`v3-only`): HTTP and runtime JSONL use schema 3, while Manifest and ordinary CLI results remain schema 2.
- **Manifest:** `manifest --json` declares `multi_job` / `startup` execution and `common.async_jobs` version 1 and optional `common.streaming` version 1.
- **Job admission:** All five commands are `async_job`; there is one active slot, with no extra queue, parallel jobs, or per-job cancellation.
- **Streaming:** With `--streaming`, only `send` and `send-file` are accepted; other commands remain available without streaming.

- **Control and events:** Worker stdout is JSONL. Its HTTP control plane binds only to `127.0.0.1`, and the `ready` event supplies the selected endpoint URLs.
- **Live session:** A live Worker holds one COM port or TCP client connection through a persistent session.
- **Simulation:** In ordinary (non-Streaming) simulation, profile `loopback-v1` retains each written byte for later reads without opening hardware. In Streaming simulation, loopback bytes are reported as `rx` events as they arrive and are not accumulated for a later read.
- **Stop:** `/stop` closes the session without sending device-specific bytes, but it does not interrupt an ordinary job already in progress (except that `send-file` stops cooperatively between chunks); with a long timeout, shutdown therefore waits for the active job to finish. See the [Serial Worker contract](../contracts/serial-worker-contract.md) for requests, events, and lifecycle details.

Worker commands are `send`, `send-file`, `receive`, `query`, and `run-sequence`.

### Ordinary Worker RX completion

`receive_mode` is optional. `query` sends TX before RX and does not support `single`.

| Mode | Receive | Query | Required setting / behavior |
| --- | --- | --- | --- |
| `single` | Default | Not supported | One read. |
| `delimiter` | Supported | Default | `delimiter_hex`; read through the delimiter, including it in RX. |
| `fixed` | Supported | Supported | `expected_bytes`; succeeds only after receiving exactly that many bytes. Does not accept `max_bytes`. |
| `idle` | Supported | Supported | `idle_gap_ms`; with no buffered bytes, the first byte uses the transport Read Timeout, then a quiet gap completes RX. Reaching the byte cap before the quiet gap fails with ReadLimitExceeded. |

- **Receive limit:** For non-fixed modes, `max_bytes` is a limit, not a required length (default 1024).
- **Success:** Receive/Query results use `rx_hex` and `rx_bytes`.
- **Failure:** Read Timeout and ReadLimitExceeded fail the job.
- **Read-timeout details:** A confirmed ordinary Receive/Query Read Timeout adds `error.details.reason: "read_timeout"`.
- **Partial RX:** Partial RX, when supplied by Core, uses `partial_hex` and `partial_bytes`. On a legacy `single` Receive timeout, the partial fields are present and empty (`partial_hex: ""`, `partial_bytes: 0`).
- **Multi-read failure:** On a confirmed Read Timeout or ReadLimitExceeded in a multi-read mode, only already-reported Session partial RX is consumed.
- **Retained bytes:** Unreported trailing Session bytes and unread OS/device RX are retained, so later operations may receive delayed bytes.
- **Text fields:** Optional UTF-8 `rx_text` and `partial_rx_text` are derived by Orchestrator, not returned directly by Serial Worker.

See the [Serial Worker Contract](../contracts/serial-worker-contract.md) for exact arguments and results.

### Raw file jobs

Submit raw files using `POST /command` with, for example:

```json
{"schema_version":3,"command":"send-file","arguments":{"path":"C:\\TestData\\payload.bin"},"job_id":"send-file-001"}
```

- **Path and transfer:** The path must be an absolute local-disk path accessible on the Worker host (on Windows, UNC/network-share paths are not accepted). `send-file` streams raw bytes in chunks of up to 4096 bytes each and reports `file_bytes` and confirmed `bytes_written`, without payload hex.
- **Stop:** `/stop` does not interrupt other ordinary jobs already in progress, but for `send-file` it cooperatively stops remaining chunks after current I/O returns; an already completed transfer remains successful. With a long timeout, shutdown waits for an active ordinary job to finish.
- **Simulation:** Ordinary (non-Streaming) simulation retains loopback bytes in memory for later reads, so prefer small files there; Streaming simulation instead reports loopback bytes as `rx` events and does not accumulate them. See the Worker contract for partial results and errors.

### Job completion and shutdown

- **Job admission and completion:** HTTP `202` acknowledges admission. Completion uses `job_finished` with `state: "succeeded"` or `"failed"`, `ok`, `result`, and a Common Error or null; `GET /status` exposes the same terminal in `last_job`.
- **Shutdown:** `/stop` returns HTTP `200`, `status: "accepted"`; it does not interrupt an ordinary job already in progress (except `send-file` between chunks), so shutdown may wait for that job, and still requires summary, stdout EOF, and actual process exit.

### Sequence jobs

`run-sequence` accepts an inline Sequence object whose transport and settings must
match the Worker startup settings. See the
[Serial Orchestrator workflow contract](../contracts/serial-orchestrator-workflows.md)
for current integration behavior and boundaries.
