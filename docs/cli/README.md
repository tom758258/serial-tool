# Serial Tool CLI / Worker

This README provides engineering command reference, automation and development information. For operator workflows, use the [CLI User Guide](USER_GUIDE.md); for precise machine fields and lifecycle, use the published contracts.

## Quick Navigation

- [Documentation Set](#documentation-set)
- [Purpose and Current Scope](#purpose-and-current-scope)
- [Package Contents and Integration](#package-contents-and-integration)
- [Requirements](#requirements)
- [Installation and Invocation](#installation-and-invocation)
- [Development and Build](#development-and-build)
- [Quick Start](#quick-start)
- [Communication Settings](#communication-settings)
- [Execution Modes](#execution-modes)
- [Command Reference](#command-reference)
- [Interactive Terminal](#interactive-terminal)
- [Auto TX](#auto-tx)
- [Sequence](#sequence)
- [Worker](#worker)
- [Worker RX Streaming](#worker-rx-streaming)
- [Orchestrator Integration](#orchestrator-integration)
- [Output Formats](#output-formats)
- [Exit Codes and Errors](#exit-codes-and-errors)
- [Examples](#examples)
- [Stopping and Cleanup](#stopping-and-cleanup)
- [Testing and Validation](#testing-and-validation)
- [Safety and Limitations](#safety-and-limitations)
- [Troubleshooting](#troubleshooting)

## Documentation Set

- [CLI User Guide](USER_GUIDE.md) — operator procedures.
- [Project README](../../README.md) — project overview and builds.
- [Core README](../core/README.md) — transport and ownership.
- [Desktop README](../desktop/README.md) — native frontend and integration.
- [Serial CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md)
- [Serial Worker Contract](../contracts/serial-worker-contract.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Serial Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md)
- [Common Worker Protocol](../contracts/common-worker-protocol.md)
- [Common Streaming Extension](../contracts/common-streaming-extension.md)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [AGENTS.md](../../AGENTS.md), [Testing Guidelines](../testing-guidelines.md)

## Purpose and Current Scope

The CLI serves engineering diagnostics, local automation and persistent noninteractive Worker consumers. It supports UART/COM and raw TCP client, not server mode, framing, TLS, reconnect or arbitrary device-specific protocol logic. Ordinary one-shot results and Worker have distinct contracts.

## Package Contents and Integration

| Path under `crates/serial-tool-cli/` | Responsibility |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | Executable entry, Clap parsing, one-shot and output mapping |
| `src/terminal.rs`, `src/auto_tx.rs` | Human-facing persistent runtime adapters |
| `src/sequence.rs`, `src/sequence_result.rs` | Sequence validate/run commands and result mapping |
| `src/worker.rs` | Persistent HTTP/JSONL Worker, job admission and lifecycle |
| `src/help.rs`, `help/` | Bundled offline guide |

`serial-tool-cli` is a Cargo member; `serial-tool` is its executable. Transport and Sequence behavior belong to `serial-tool-core`, and Desktop uses Core directly.

## Requirements

- Windows release: extract the complete distribution and run `serial-tool.exe` directly, without Cargo.
- Source build: Rust toolchain for edition 2024 and the locked dependencies; no Tauri or npm installation is necessary for building just the CLI.
- Live UART requires an accessible OS device/driver; Live TCP requires a reachable client endpoint. No hardware is needed for simulation or dry-run.
- Offline Help uses the system default browser; network is not required.

## Installation and Invocation

Use the Windows release directory or build from the repository root. Examples use `serial-tool` for a binary on PATH; in PowerShell use `.\serial-tool.exe` in the extracted directory, or `cargo run -p serial-tool-cli --locked -- <command>` from the repository root. Only the arguments after `--` are executable arguments.

## Development and Build

From the repository root:

```sh
cargo build -p serial-tool-cli --locked
cargo build -p serial-tool-cli --release --locked
cargo test -p serial-tool-cli --locked
cargo run -p serial-tool-cli --locked -- --help
```

The root workspace builds Core and CLI, not Tauri. The release CLI is under `target/release/` (`serial-tool.exe` on Windows). The repository's `scripts/build-all.ps1` builds and copies the two Windows EXEs for the distribution; this is not required for a CLI-only documentation check.

## Quick Start

Inspect the interface before naming a live resource. These examples perform no connection or device I/O (port discovery only enumerates OS ports).

```sh
serial-tool --help
serial-tool manifest --json
serial-tool list-ports
serial-tool send --port COM4 --baud 115200 --text "STATUS?" --dry-run --json
serial-tool query --transport tcp --host 127.0.0.1 --tcp-port 5025 --text "STATUS?" --until-text "OK" --dry-run --json
```

Replace example Live addresses only for separately authorized device access.

## Communication Settings

| Parameter | Applies | Meaning and constraint |
| --- | --- | --- |
| `--transport` | Connection | serial (default) or tcp; do not mix transport-only options |
| `--port` | UART Live | Nonempty port name; forbidden in Simulation |
| `--baud` | UART | Positive u32, required; Sequence run reads file settings |
| `--host` | TCP Live | IP or hostname, not URL; forbidden in TCP Simulation |

Other parameters are listed below (milliseconds unless stated).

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
| `--control-port` | Worker | Range `0..65535`; default `0` selects an available local control port automatically |
| `max_bytes` | Worker `receive` / `query` (non-fixed) | Default `1024`; range `1..1048576` |
| `expected_bytes` | Worker `fixed` mode | Required; range `1..1048576` |
| `idle_gap_ms` | Worker `idle` mode | Required; positive, up to `4294967295` |
| `delimiter_hex` | Worker `receive` / `query` `delimiter` mode | Required; `1..=max_bytes` bytes |

UART/TCP connection flags apply to commands that accept connection settings; `sequence run` instead takes its UART line settings or TCP `io_timeout_ms` from the Sequence file (TCP `--connect-timeout-ms` remains a CLI option, as described under Sequences).

- **Scope:** `receive`, `query`, and `sequence run` accept `--rx-display hex|text|both` (default `hex`). RX remains raw bytes internally; `--rx-display` changes only human-readable text output.
- **Display modes:** `hex` uses spaced uppercase bytes, `text` uses lossy UTF-8 with control characters escaped, and `both` shows both.
- **Machine output:** JSON/JSONL machine output remains canonical lowercase hex regardless of `--rx-display`.

## Execution Modes

| Command | UART | TCP | Dry-run | Simulate | Live |
| --- | --- | --- | --- | --- | --- |
| `user-guide`, `manifest`, `list-ports` | No device I/O | No device I/O | Not needed | No | No |
| `send`, `receive`, `query` | Yes | Yes | Yes | No | Yes |
| `terminal`, `auto-tx` | Yes | Yes | No | loopback-v1 | Yes |
| `sequence validate` | Format check | Format check | No I/O | No mode | No |
| `sequence run` | Yes | Yes | No | loopback-v1 | Yes |
| Ordinary `worker` | Yes | Yes | No | loopback-v1 | Yes |
| Streaming `worker` | Yes | Yes | No | loopback-v1, periodic-rx-v1 | Yes |

One-shot defaults operate Live unless `--dry-run` is selected; persistent commands require explicit `--mode live|simulate` (including Sequence run). Dry-run validates a request, including file input where applicable, without opening ports, connecting sockets or resolving DNS. Simulation executes against an in-memory transport and is not proof of Live behavior.

## Command Reference

Use `serial-tool <command> --help` for syntax (Clap also supplies `-h`/`--help` and root `-V`/`--version` flags). The ten product top-level commands are:

| Command | Purpose | Command-specific parameters |
| --- | --- | --- |
| `user-guide` | Open embedded offline guide | `--lang en\|zh-TW` (default en) |
| `manifest` | Static tool identity / Worker capabilities | Output options |
| `list-ports` | Discover serial ports without opening | Output options |
| `send` | Raw write + flush | One of `--text`, `--hex`, `--file`; `--dry-run`; connection and output flags |
| `receive` | Single bounded raw read | `--max-bytes`, `--rx-display`, `--dry-run`; connection and output flags |
| `query` | Write/flush, then delimiter read | One of `--text`, `--hex`; one of `--until-text`, `--until-hex`; `--max-bytes`, `--rx-display`, `--dry-run`; connection/output |
| `terminal` | Persistent interactive terminal | Mode/profile, connection, RX/TX display, TX format and line ending |
| `auto-tx` | Periodic fixed payload | Mode/profile, connection, one payload, interval, RX/TX display |
| `sequence` | Validate / run Sequence file | Subcommands below |
| `worker` | Local machine interface | Mode/profile, connection, control port and streaming |

### Offline commands

```sh
serial-tool user-guide
serial-tool user-guide --lang zh-TW
serial-tool manifest --format jsonl
serial-tool list-ports --json
```

The Manifest is static and does not enumerate or open devices. Discovery returns port name/type and USB VID/PID/optional strings. `user-guide` opens bundled English or Traditional Chinese Help in the default browser; not a machine invocation.

### One-shot send, receive and query

| Option | Applies | Constraint |
| --- | --- | --- |
| `--text <TEXT>` | send, query | Nonempty UTF-8, exact bytes |
| `--hex <HEX>` | send, query | Nonempty pairs of hex digits; ASCII spaces allowed |
| `--file <FILE>` | send | Nonempty readable whole-file input, mutually exclusive with text/hex |
| `--until-text <TEXT>`, `--until-hex <HEX>` | query | Exactly one nonempty delimiter, must fit max bytes |
| `--max-bytes <N>` | receive, query | 1–1048576; default 1024 |
| `--rx-display <MODE>` | receive, query, sequence run | hex (default), text or both |
| `--format <FORMAT>`, `--json` | one-shot machine-capable commands | text (default), json, jsonl; alias mutually exclusive |
| `--dry-run` | send, receive, query | Validate without I/O |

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

- **UART:** `--transport` defaults to `serial`; Serial `send`, `receive`, and `query` require `--port` and `--baud`. Line settings use `--data-bits`, `--parity`, `--stop-bits`, `--flow-control`, and `--timeout-ms` (see Communication Settings).
- **TCP:** TCP requires `--transport tcp`, `--host`, and `--tcp-port`, without UART options. Use `--connect-timeout-ms` and `--io-timeout-ms` for its timeouts (see Communication Settings).
- **Transport constraints:** Transport-only options cannot be mixed. TCP Live supports IPv4, IPv6, and hostnames; dry-run never resolves DNS.
- **Receive and dry-run:** `receive` performs one bounded read. Dry-run validates the plan without opening or checking the port.
- **Output:** Use `--format text|json|jsonl` (default `text`), or `--json` as an alias for `--format json`. `--json` and `--format` cannot be combined. See the [Serial CLI machine contract](../contracts/serial-cli-jsonl-contract.md) for event fields and exit codes.

## Interactive Terminal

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

## Auto TX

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

## Sequence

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

| HTTP endpoint | Behavior |
| --- | --- |
| `GET /status` | In-memory status; no device I/O |
| `POST /command` | Async admission, one active slot |
| `POST /stop` | Accept stop and wait for existing work cleanup |

| Command | Arguments | Result |
| --- | --- | --- |
| `send` | `tx_hex` | `tx_hex`, `tx_bytes` |
| `send-file` | `path` | `file_bytes`, `bytes_written` |
| `receive` | `receive_mode`, mode arguments | `rx_hex`, `rx_bytes` |
| `query` | `tx_hex`, `receive_mode`, mode arguments | `tx_hex`, `tx_bytes`, `rx_hex`, `rx_bytes` |
| `run-sequence` | `sequence` | `sequence_version`, `step_results`, `transcript` |

`POST /command` accepts only top-level `schema_version`, `command`, `arguments`, `job_id`; schema must be exact JSON integer 3, no request context. JSONL lifecycle: Ready, non-terminal Accepted/Started, terminal `job_finished`, Stop Requested/Error where applicable, Summary, stdout EOF and process exit. Job result is distinct from Summary. See Worker contract for precise arguments and result fields.

## Worker RX Streaming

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

## Orchestrator Integration

The Orchestrator consumes the Manifest, Ready endpoints, job result and shutdown evidence. Serial does not own recipes, templates, scheduling, capture buffers or workflow policy. Current integration separates ordinary Foreground commands from the optional RX Streaming path, according to the [Serial Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md). An HTTP admission response does not prove completion; retain the native terminal result or status snapshot according to the contract. A failed send may have partially reached the device; never retry automatically solely because a reply was lost.

## Output Formats

| Surface | Version | Behavior |
| --- | --- | --- |
| Manifest | `schema_version: 2` | Static object, no timestamp/ok or I/O |
| One-shot JSON/JSONL | `schema_version: 2` | One complete object / exactly one object line |
| Worker HTTP and runtime JSONL | `schema_version: 3` | Common v3-only; one run ID, events plus endpoints |
| Sequence file | `sequence_version: 1` | Independent persistent format |

Non-Manifest one-shot JSON/JSONL result objects use `event`, `schema_version: 2`, UTC `timestamp_utc` and `ok`; Serial one-shot retains the original key set/port, TCP adds transport and settings. TX/RX use separator-free lowercase hex and byte counts. Sequence results use completed step results and logical transcript only, not a wire capture. See [CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md).

Worker JSONL runtime events use `event`, `schema_version: 3`, `timestamp_utc` and `run_id`. Worker HTTP responses use schema 3 with endpoint-specific fields: `GET /status` includes an observation timestamp, while command and stop responses have no runtime event or timestamp. In Worker JSONL, `ok` is included in `job_finished`, `summary` and Serial's structured `error`, not every event; the HTTP status response can carry a terminal snapshot with its own `ok`. See the [Serial Worker Contract](../contracts/serial-worker-contract.md).

| Human presentation | Applies |
| --- | --- |
| hex / text / both | receive, query, sequence run; also persistent Terminal/Auto TX |
| stream / hex-stream | Terminal/Auto TX only |
| JSON / JSONL | One-shot machine-capable commands; not Terminal/Auto TX |
| Worker JSONL | stdout machine events, stderr diagnostics |

Human hex is uppercase spaced bytes. Human text escapes controls, lossy UTF-8 decoding; `--rx-display` does not alter machine bytes.

## Exit Codes and Errors

| Exit code | Meaning |
| --- | --- |
| 0 | Successful operation, validation or dry-run; not physical protocol verification |
| 2 | Argument/parser, input/file input, validation or Sequence input failure |
| 3 | Connection, discovery, timeout, device I/O, execution or Help/open error |

Clap may report to stderr before machine handling starts. After machine handling starts, one-shot error objects contain `ok: false`, `command`, `message`, `exit_code` and available partial fields. Sequence StepRunner failure includes failing step and completed evidence. A one-shot stdout outage does not panic/retry: success exits 3, an existing failure retains its original exit code. A failed ordinary Worker job is not necessarily a fatal Worker exit; inspect its terminal, summary and process exit separately.

## Examples

Use small local files and the Sequence JSON examples above. These dry-run and Simulation invocations never open a physical port or device socket. For `payload.bin`, supply a nonempty local test file; for `sequence.json`, save the UART Sequence example above.

```sh
serial-tool send --port COM4 --baud 115200 --hex "00 FF 0D 0A" --dry-run --format jsonl
serial-tool send --port COM4 --baud 115200 --file payload.bin --dry-run --json
serial-tool receive --transport tcp --host 127.0.0.1 --tcp-port 5025 --max-bytes 256 --dry-run --json
serial-tool sequence validate --file sequence.json --json
serial-tool sequence run --file sequence.json --mode simulate --simulation-profile-id loopback-v1 --json
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --text "OK" --interval-ms 1000
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

Finish Terminal with EOF/Ctrl+C, Auto TX with Ctrl+C; for each Worker use its Ready `stop_url` and drain JSONL. Do not launch both Worker examples in sequence expecting the first to exit without a stop request.

## Stopping and Cleanup

- One-shot and Sequence runs close their transport on completion or failure. A successful parse is not completion of I/O.
- Terminal EOF/Ctrl+C and Auto TX Ctrl+C disconnect the persistent connection; blocking calls can delay shutdown.
- Worker Stop is acceptance only; ordinary active jobs are not interrupted except cooperative send-file chunk boundaries. No device-specific bytes, generic job cancel or implicit retry.
- For lost Worker stdout, reject work and release resources without resending TX. A lost accepted/started event prevents that job from starting; an unreachable terminal/summary is not redelivered. Keep earlier terminal evidence and inspect actual process exit.

## Testing and Validation

Use focused CLI evidence (help, dry-run, simulation, existing tests) before workspace baseline. From the repository root:

```sh
cargo test -p serial-tool-cli --locked
cargo test --workspace --locked
```

Follow [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md). Windows release acceptance is a distinct hardware-free packaging gate, not required for README-only checks. Live COM/TCP requires separate authorization.

## Safety and Limitations

- Use explicit connection settings; never infer an actual COM port or external TCP destination from these examples.
- Avoid sensitive payloads in machine output or logs; one-shot send-file hex can disclose the entire file. Worker send-file reports confirmed counts, not payload.
- No device-protocol ACK guarantee, TCP server, TLS, persistent job history, automatic reconnect or general cancellation. Simulation does not verify hardware.
- No large arbitrary-rate streaming guarantee or replay. Use a consumer appropriate to observed rates.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Port missing or cannot open | `list-ports`, device/driver, other terminal may hold resource, permission |
| Unexpected bytes | UART baud/data/parity/stop/flow; exact UTF-8 vs Hex; no implicit line ending |
| TCP refused / timeout / EOF | Host and port (not URL), connect vs I/O timeout; EOF is broken connection, not idle timeout |
| Empty or invalid Hex/file | Nonempty payload, paired Hex digits, readable file |
| Invalid flags | Use command help and mutually exclusive transport/payload/delimiter/output options |
| Sequence reject | v1 JSON, unique IDs, read bounds, transport/settings match; validate before run |
| Worker not ready / job failed | Check profile, device/resource, bind, JSONL error and summary; HTTP admission is not terminal evidence |
| Unsupported profile or command | periodic-rx-v1 is Streaming simulation only; Streaming rejects receive/query/run-sequence |
| Stop delayed | Accepted job/active I/O can take time to finish; observe final evidence |
| Broken output pipe | Do not retry TX blindly; inspect exit status and known terminal evidence |
