# Serial CLI JSON / JSONL Contract

This document defines the current `serial-tool` command-line machine surface.
Ordinary one-shot results and Manifest keep exact integer `schema_version: 2`.
Worker runtime JSONL and HTTP use exact integer `schema_version: 3` under the
[Common CLI JSON / JSONL contract](common-cli-jsonl-contract.md) revision 3.0.
Dry-run, Sequence v1, and other independent contracts are unchanged.
Consumers should ignore unknown optional fields.

## Commands and output

The one-shot commands are `manifest`, `list-ports`, `send`, `receive`, `query`,
`sequence validate`, and `sequence run`. The Sequence file format is defined by
the [Serial Sequence contract](serial-sequence-contract.md). The persistent
`worker` runtime is defined by the Serial Worker Contract.
Each accepts `--format text|json|jsonl` (default `text`) or `--json` as an alias
for `--format json`. Each one-shot machine command writes one complete JSON
object to stdout. JSONL output has exactly one object line. Text mode writes
human-readable output to stdout and errors to stderr. If a one-shot result
cannot be written to stdout (for example, the downstream reader closed the
pipe), the command does not panic or rerun: a successful result exits `3`,
and a failed result keeps its original exit code, with a diagnostic on
stderr.

`receive`, `query`, and `sequence run` accept `--rx-display hex|text|both`
with default `hex`. This runtime presentation option affects only text-mode
stdout. Raw RX bytes remain authoritative, and JSON/JSONL machine fields keep
their canonical lowercase hex representation regardless of the option. Human
hex is uppercase and space-separated. Human text uses lossy UTF-8 decoding,
preserves printable Unicode, and escapes terminal control characters rather
than sending them to the terminal. `both` presents hex and text together.

Runtime result objects include `event`, `schema_version`, UTC ISO 8601
`timestamp_utc`, and `ok: true`; the static `tool_manifest` object is
excluded and carries neither `timestamp_utc` nor `ok`. `send`, `receive`,
and `query` also include
`command`. Existing Serial outputs keep their original `port` field and
key set; TCP outputs additionally have `transport: "tcp"` and `tcp_settings`
with `host`, `port`,
`connect_timeout_ms` and `io_timeout_ms`. `send` and `query` include `tx_hex` and
`tx_bytes`; `receive` and `query` include `rx_hex` and `rx_bytes`; `query`
includes `delimiter_hex`. Hex is lowercase, has two digits per byte, and has
no separators. Raw bytes remain authoritative; UTF-8 decoding is not required.

`send` accepts exactly one of `--text`, `--hex`, or `--file`. File input reads
a complete nonempty file as raw bytes, without text decoding, hex parsing,
or newline conversion, then uses the existing send-and-flush operation.
Dry-run may read and validate the file but performs no serial I/O. Empty,
missing, or unreadable files are input errors (exit 2). File input does not add
machine fields or change Schema 2; `tx_hex` and `tx_bytes` describe the loaded
bytes exactly. `query` continues to accept only `--text` or `--hex` for TX.

`terminal` and `auto-tx` are human-facing persistent commands. Neither accepts
`--json` or `--format`; both are outside this one-shot JSON/JSONL contract.
Both accept `--rx-display hex|text|both|stream|hex-stream` and
`--tx-display hex|off`. Hex Stream emits uppercase two-digit RX bytes to
stdout with exactly one space between bytes across events, no prefix or
event-boundary newline, and flushes each RX event. Stream and Hex Stream send
lifecycle diagnostics and TX logs to stderr; `--tx-display off` hides only TX
presentation.

`auto-tx` requires Live mode with the selected transport resource, or Simulation
mode with `--simulation-profile-id loopback-v1`, the connection settings used by Terminal,
one of `--text`, `--hex`, or `--file`, and a positive integer `--interval-ms`.
It reads file input once before connecting and repeats the loaded bytes.
Core's existing periodic runtime sends immediately, then waits the interval
after each completed send and flush, without catch-up sends. RX monitoring
continues during Auto TX. Ctrl+C stops periodic TX and disconnects. Input
errors exit 2; connection or device I/O errors exit 3.
The Worker machine contract remains unchanged.

## Transport selector

For applicable one-shot and persistent commands, `--transport serial|tcp`
defaults to `serial`. Serial requires `--port` and `--baud` for one-shot
Live `send`, `receive`, and `query` operations and for persistent commands
(or `--baud` for permitted Simulation), and retains the line setting
defaults. `sequence run` does not accept `--baud`: its UART line settings,
including baud rate, come from the Sequence file. TCP Live requires
`--host` and `--tcp-port` (1..65535), with `--connect-timeout-ms` default
3000 and `--io-timeout-ms` default 1000.
TCP forbids UART-only arguments; Serial forbids TCP-only arguments. TCP
Simulation requires only the supported profile, with no Host/Port, no Socket
and no DNS. The `periodic-rx-v1` profile remains exclusive to Streaming
Worker Simulation. One-shot `send`, `receive`, `query` expose only Live or
Dry-run, not a new Simulation mode. `sequence run --transport tcp` derives
its I/O timeout from the Sequence file (no separate `--io-timeout-ms` flag).
CLI argument/validation errors exit 2; runtime connect and I/O errors exit 3.

## Events

- `tool_manifest`: static tool identity with `tool_id: "serial"`,
  `tool_version`, and `worker_protocol` containing
  `compatibility_policy: "v3-only"` and `schema_versions: [3]`,
  `execution: {"model":"multi_job","context_binding":"startup"}`,
  and `features: {"common.async_jobs":{"contract_version":1},"common.streaming":{"contract_version":1,"lifecycles":["run_bound"]}}`.
  The Manifest always declares `common.streaming`; whether a Worker runtime
  adopts it depends on `--streaming` (without it, the runtime adopts only
  `common.async_jobs`).
  `commands` contains exactly `send`, `send-file`, `receive`, `query`, and
  `run-sequence`, each with `kind: "async_job"`. Manifest schema remains 2.
  This command performs no port discovery, HTTP bind, or device I/O. The Worker surface is
  defined in the [Serial Worker contract](serial-worker-contract.md).
- `list-ports`: discovery result with `count` and `ports`. Each port has `port`
  and `type` (`usb`, `pci`, `bluetooth`, or `unknown`). USB ports also have
  numeric `vid` and `pid` and optional `serial_number`, `manufacturer`, and
  `product` values. Discovery does not open ports.
- `send`, `receive`, `query`: completed raw device operations. `receive` performs
  one bounded raw read. `query` writes and flushes TX, then reads through a raw
  delimiter using Core's session buffer.
- `dry_run`: plan validation for `send`, `receive`, or `query`, with `command`,
  applicable settings/target and TX, delimiter or `max_bytes` fields.
  UART preserves its original fields, including `performs_serial_io: false`
  and `serial_settings`; TCP additionally emits `transport: "tcp"`,
  `performs_tcp_io: false` and `tcp_settings`.
  Neither mode opens the port/socket or performs DNS; `run_id` is omitted.
- `sequence_validate`: successful no-I/O UART/TCP Sequence format validation with `ok: true`,
  `sequence_version: 1`, and `defined_steps`, the recursively defined Step
  count (not the runtime execution count).
- `sequence_run`: successful one-shot execution with `ok: true`,
  `sequence_version: 1`, `mode` (`live` or `simulate`), `step_results`, and
  `transcript`. Existing UART result fields are unchanged and UART Live results
  contain `port`; TCP adds `transport: "tcp"`, with Live results containing
  `tcp_settings` (I/O timeout from the Sequence JSON), while
  simulation results contain `simulation_profile_id`. Neither has `run_id`
  or `worker_job_id`.
  `step_results` preserve completion order, including each repeat child
  execution. Each result has `step_id`, `type`, and a type-specific field:
  `bytes_written` for text/byte sends, `file_name`, `file_bytes`, and
  `bytes_written` for `send_file`, `requested_duration_ms` for wait, `rx_hex` and
  `rx_bytes` for reads, or `completed_iterations` for repeat. Transcript
  entries have `step_id`, `direction` (`tx` or `rx`), `hex`, and `bytes`. They
  represent logical I/O from completed steps, not a physical-wire capture.
  A `send_file` has no TX Transcript entry and neither its Step Result nor
  Sequence JSON/JSONL output carries the full file payload.
- `error`: after machine handling starts, a validation or runtime failure
  contains `ok: false`, `command`, `message`, and `exit_code`. When Core
  supplies partial RX bytes, it also contains `partial_hex` and
  `partial_bytes`. This includes a TCP delimiter Query/Receive that reached
  EOF after partial RX; the failure remains a read failure (exit `3`), not a
  read timeout. Non-TCP delimiter EOF keeps the plain read-failure result
  without partial fields.
  A `sequence run` StepRunner failure also includes the failing `step_id`,
  completed `step_results`, and completed logical `transcript`. A failed
  `send_file` additionally returns `file_name`, confirmed `bytes_written`,
  and `file_bytes` only if file metadata was available; an incomplete chunk
  is never counted. The underlying
  error remains in `message`; Core partial RX appears when available.

## Worker runtime

Worker uses `ready` with runtime features and control URLs, Common Status
with `worker_state` and job snapshots, and one `job_finished` terminal for
each normally controlled job termination. Its `state` is `succeeded` or
`failed`, with required `ok`, `result`, and Common `error` fields. Domain
partial results and diagnostics remain available. Serial-specific
`job_accepted`, `job_started`, and `stop_requested` are non-terminal.
Worker fatal errors use Common `scope`, `fatal`, and Error fields, and
summary includes `fatal_error` and intended `exit_code`. Consumers must also
observe stdout EOF, subsequent errors, and actual exit. See the
[Serial Worker contract](serial-worker-contract.md) for the complete surface;
the one-shot `error` event above retains its schema-2 contract.

## Exit codes

`0` means success or dry-run success. `2` means usage, Sequence input, or
validation failure.
`3` means connection, enumeration, timeout, or device I/O failure. Clap parser
errors may use stderr and exit `2` before machine handling starts.
