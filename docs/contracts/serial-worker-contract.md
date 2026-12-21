# Serial Worker Contract

The Serial Worker implements schema `3` with `v3-only` compatibility. It uses
the lifecycle and machine output rules in the [Common Worker Protocol](common-worker-protocol.md)
and [Common CLI JSON / JSONL contract](common-cli-jsonl-contract.md). This
document defines the Serial-specific behavior.

`manifest --json` keeps Manifest schema `2`, declares Worker schemas `[3]`,
`execution.model: "multi_job"`, and `execution.context_binding: "startup"`.
Its five commands below all have `kind: "async_job"`. The Manifest
advertises `common.async_jobs` and optional `common.streaming`; a runtime
without `--streaming` adopts only `common.async_jobs` contract version 1.
Cancellation is not adopted. Optional RX streaming is available with `--streaming`,
using `common.streaming` version 1 and the `run_bound` lifecycle. Without
`--streaming`, runtime features and the existing five commands are unchanged.
Multi-job means repeated jobs on one session, with one active slot and no
additional queue or parallel jobs.
Ordinary CLI results, dry-run output, and Sequence v1 retain their independent
versions.

## Startup and ownership

`serial-tool worker --mode live --port COM4 --baud 115200 --control-port 0`
claims the explicit COM port before emitting `ready`. A TCP client uses
`serial-tool worker --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --control-port 0`
and opens the device Socket before `ready`. A failed open or HTTP bind
emits a structured `error` and failed `summary`, then exits `3` without `ready`.
`ready` means the local HTTP control plane is accepting requests and the port
has been claimed; it does not assert device protocol readiness.

`serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0`
creates a session without touching physical ports. Serial Live requires `--port` and `--baud` and forbids a Simulation profile;
TCP Live requires `--host` / `--tcp-port` and forbids UART settings. Simulate
requires the profile and forbids device resource options (Serial still needs
`--baud`, TCP does not). Invalid startup settings exit `2`. The existing `loopback-v1` simulation identity is not a physical model ID.
Every write's exact bytes become pending RX bytes in order. Reading without
pending RX deterministically times out. A separate `periodic-rx-v1` profile
is supported only for simulated Streaming Worker startup (defined below).
The actual selected profile is returned in Ready and HTTP status.

Each Worker owns one persistent `SerialSession` for its entire lifetime. The
session alone owns the serial transport and internal RX buffer. In ordinary
mode, the sole Job Runner performs serial operations; in Streaming mode, the
Core `PersistentRuntime` provides the sole Serial I/O Owner, and the Job Runner
submits TX through it. The HTTP control plane never reads or writes the COM
port directly. The startup transport, mode, device resource or simulation profile, and
its matching UART or TCP settings are fixed for that runtime.
Defaults for optional Serial line settings match the one-shot CLI: 8 data bits,
no parity, 1 stop bit, no flow control, and 1000 ms timeout. Serial requires
`--baud`; TCP does not.
For Serial simulation these settings describe the logical session and do not
represent hardware configuration. TCP has separate connect (3000ms) and I/O
(1000ms) defaults; `--connect-timeout-ms` and `--io-timeout-ms` are TCP-only.
TCP Simulation has neither Host nor device Port and performs no DNS/Socket I/O. `--control-port` defaults to `0` (OS-selected) and
accepts `0..65535`. HTTP binds only to `127.0.0.1`.

The Worker HTTP control listener continues to bind only to `127.0.0.1`.
`--control-port` is its HTTP port; `--tcp-port` is the TCP device port.
They are independent and never reused for each other. No separate TCP Worker
or Common v3 schema version is introduced.

## Optional full-duplex RX streaming

`worker --streaming` explicitly adopts the Common Optional Streaming
Extension. It is available for Live and for both supported Simulation
profiles. Only `worker --mode simulate --streaming --simulation-profile-id periodic-rx-v1`
enables autonomous RX simulation: beginning after runtime startup, it generates
one 4-byte big-endian counter value every approximately 100 ms, starting at
`00000001` and incrementing for subsequent samples, wrapping as an unsigned
32-bit counter. It does not require TX.
Writes through `send` and `send-file` succeed normally but are not echoed into
RX. A delayed poll produces at most one sample without a catch-up burst; the
interval is not a precision-timing guarantee. `periodic-rx-v1` is invalid
without `--streaming` and is not available to other CLI or Desktop modes.
`loopback-v1` remains unchanged.
The Manifest declares `common.streaming` contract version 1 with lifecycle
`run_bound`, alongside `common.async_jobs`; non-streaming runtime adoption
continues to include only `common.async_jobs`.

Streaming retains a single Serial Session and a single I/O owner, which
continuously services RX while send jobs may execute. It does not create a
second COM reader, second Common stream, multiple active jobs, or a Worker
RX FIFO. The Core owner's first Connected notification establishes RX source
readiness after the transport is open. A separate HTTP Ready or the existence
of a thread alone does not establish active monitoring.

A streaming Ready declares the runtime features and
`stream: {"lifecycle":"run_bound"}` without `stream.state`. JSONL and HTTP
status include the same lifecycle and `stream.state`, progressing to
`active` when the RX owner is ready, then `ended` on shutdown. Normal
event order is Ready, status(active), zero or more RX data events, status(ended),
summary, stdout EOF and process exit. Streaming JSONL status also contains
`active_job` and `last_job` from the existing Async Job state. A normal stop
reports `worker_state: "stopping"` at ended; a known fatal error reports
`worker_state: "failed"` and the matching Common `fatal_error`. No data may appear after ended.
HTTP status is an in-memory observation and performs no additional serial I/O.

Each Core RX observation emits one Serial-specific JSONL data event:

```json
{
  "event": "rx",
  "schema_version": 3,
  "run_id": "the-current-runtime-id",
  "timestamp_utc": "2026-11-01T10:00:00Z",
  "rx_hex": "00ff0d0a",
  "rx_bytes": 4
}
```

`rx_hex` is lowercase hex without separators; `rx_bytes` is the number of
raw bytes. Boundaries reflect available reads, not device frames. No text
decoding, CR/LF insertion, protocol interpretation, replay, or retained
Workflow buffer is supplied. Timestamps represent host event observation.
The stream contains **RX only**; TX completion/failure remains an ordinary
`job_finished` event for `send` or `send-file`.

Streaming mode accepts **only** `send` and `send-file`. Requests for
`receive`, `query`, or `run-sequence` return HTTP 400 with the existing
Common validation-error shape before admission, do not consume the active
job slot and never read from the serial port. This applies even to
TX-only sequences. In non-streaming mode all five commands remain available
with their original results and stop behavior. Streaming does not introduce
job cancellation or a TX job queue.

During streaming, `send-file` retains the existing 4096-byte chunk,
write/flush confirmation, partial `bytes_written`, and cooperative stop
semantics. The Core owner services pending RX between queued TX chunks;
this does not guarantee arbitrary rates, nonblocking OS writes, or zero
loss under saturation. No additional high-throughput buffer or FIFO is
introduced. Known transport failures abort monitoring and lead to failed
Worker cleanup evidence rather than an apparently healthy Active stream.
An explicitly requested stop finishes any accepted job under existing
rules, shuts down the RX owner, emits ended and then the existing summary.
Data not observed by the host before the receive service stops cannot be
guaranteed to have been captured.

## HTTP control plane

`GET /status` returns a memory-only, non-mutating schema-3 object with
`service`, `run_id`, `status`, `mode`, `transport`, absolute `status_url`, `command_url`,
`stop_url`, `features`, `worker_state`, `active_job`, `last_job`, `fatal_error`,
and `timestamp_utc`. Serial has `serial_settings`; TCP has `tcp_settings`
(Host, device Port, connect/I/O timeouts in Live; timeouts only in Simulation).
Serial Live status includes `port`; simulation status includes
`simulation_profile_id`. Status is `ready`, `busy`, or `stopping` while the
control plane is reachable. This `status` is Serial-specific; Common
`worker_state` is `running` even while a job is busy, and `stopping` after
stop acceptance. `fatal_error` is null during normal operation. Status never
queries hardware or changes the session.

`active_job` is null or contains `worker_job_id`, `job_id`, `command`,
`state` (`queued` or `running`), and `timestamp_utc` when that state was established.
`last_job` is null or the complete most recent terminal, including `state`,
`ok`, `result`, `error`, domain diagnostics, and a fixed `timestamp_utc`.
Polling changes only the outer observation time, not the terminal timestamp
or outcome. JSONL and status retain the same terminal identity and result;
there is no persistent history.

`POST /command` accepts only `schema_version`, `command`, `arguments`, and
`job_id` at the top level. Request-level `context` and unknown fields are
forbidden. `schema_version` must be the exact JSON integer token `3`;
`2`, `"3"`, `true`, `3.0`, and `3e0` are invalid. `command` must
be a non-empty string; `arguments` may be omitted or must be an object; and
`job_id`, when present, must be a string. Commands cannot override startup
context. Inline byte arguments use raw bytes encoded as hex. ASCII whitespace in
hex is ignored; an empty value, odd digit count, or non-hex digit is rejected.

| Command | Arguments | Result |
| --- | --- | --- |
| `send` | required `tx_hex` string | `tx_hex`, `tx_bytes` |
| `send-file` | required absolute local `path` string | `file_bytes`, `bytes_written` |
| `receive` | optional `receive_mode`; mode-specific receive arguments | `rx_hex`, `rx_bytes`; `delimiter_hex` only in delimiter mode |
| `query` | required `tx_hex`; optional `receive_mode`; mode-specific receive arguments | `tx_hex`, `tx_bytes`, `rx_hex`, `rx_bytes`; `delimiter_hex` only in delimiter mode |
| `run-sequence` | required `sequence` inline Sequence v1 JSON object | `sequence_version`, `step_results`, `transcript` |

`receive_mode` is optional: Receive defaults to `single` (one read); Query
defaults to `delimiter` (TX then read until the delimiter). Receive also
supports `delimiter`, `fixed`, and `idle`; Query supports `delimiter`, `fixed`,
and `idle` but not `single`. All modes are ordinary foreground reads with no
new command or streaming operation.

- `single`: optional `max_bytes` (default 1024).
- `delimiter`: required nonempty `delimiter_hex`, optional `max_bytes` (default 1024);
  a multi-byte delimiter must fit within the limit and is included in RX.
- `fixed`: required `expected_bytes` in `1..=1048576`. This is the exact
  required length and read bound; `max_bytes` is not accepted in this mode.
- `idle`: required `idle_gap_ms`, a positive integer of at most `4294967295`
  milliseconds; optional `max_bytes` (default 1024). The first byte uses
  the configured transport read timeout; after the first RX, each gap uses a
  separate bounded read. A quiet gap completes normally. Reaching the byte
  cap before a quiet gap returns `ReadLimitExceeded`.

All `max_bytes` values must be in `1..=1048576`. Each mode accepts only its
listed arguments (plus `receive_mode` and, for Query, `tx_hex`). Unknown
fields, invalid types, and missing required arguments are rejected before
admission or serial I/O.
`run-sequence` accepts only `arguments.sequence`; paths, file names, and
serialized Sequence strings are not accepted. The object follows the
[Serial Sequence contract](serial-sequence-contract.md). Core parses and
validates the complete unified Sequence v1 `transport.type/settings` before
admission. The Worker accepts only the Sequence transport matching its startup transport.
Serial compares baud, data bits, parity, stop bits, flow control and timeout.
TCP compares `io_timeout_ms` only; TCP Sequence files do not store Host, Port
or Connect Timeout. The port is a separate runtime resource.
A mismatch or invalid definition returns HTTP `400` with
`status: "error"` and Common Error code `validation_error` before admission
or any serial I/O. The Worker never reconfigures or replaces its session for a
Sequence.
Inline Sequence `send_file` steps use an absolute path on the Worker host
and stream file contents in fixed 4096-byte chunks via the same ordinary
`StepRunner`. These are local path references, not uploaded bytes. Path
syntax is validated at admission, file presence and readability at execution.
Successful file steps report `type: send_file`, `file_name`, `file_bytes`,
and confirmed `bytes_written`, omitting their full TX bytes from Transcript.
Failed file steps preserve the normal `sequence_execution_error` and
`step_id`, completed Step Results and Transcript, plus top-level `file_name`,
confirmed `bytes_written`, and `file_bytes` if metadata was available.
A File I/O failure does not itself make the Worker fatal; a TCP Write/Flush
failure retains the existing fatal transport cleanup behavior. This does not
change the standalone `send-file` command's behavior or the Streaming Worker's
lack of `run-sequence`.

Requests over 16 MiB or with headers over 16 KiB are rejected. The control
plane uses one active slot and does not queue further commands.

Every command response contains `schema_version: 3`, `run_id`, `status`,
`command`, `job_id`, `kind`, `worker_job_id`, and `error`. Valid admitted
commands return HTTP `202`, `status: "accepted"`, `kind: "async_job"`,
`error: null`, and a unique `worker_job_id` (`job-1`, `job-2`, and so on).
A second command while a job is queued or running returns HTTP `409`,
`status: "rejected"`, and Common Error category `admission`, with code and
Serial-specific `reason` set to `busy` or `stopping`. Invalid requests return
HTTP `400`, `status: "error"`, and Common Error category `validation`, code
`validation_error`. Runner handling failures use HTTP `500`, category
`worker`, code `runtime_error`. Rejections and errors have
`worker_job_id: null`; they create no job, except for the stdout
delivery failure described under Runtime JSONL, where the queued job is
counted but never started. A safely identifiable string
`command` or `job_id` is echoed, otherwise null; `kind` is null when unknown.
Common Error always contains `category`, `code`, non-empty `message`, and an
object `details`. Never automatically retry a command with possible serial
side effects after a timeout, disconnect, missing response, or HTTP `500`.

In ordinary mode, the runner uses Core `write_all` and `flush` for `send`,
Core `read` for legacy single-read Receive, Core `read_until` for
delimiter Receive/Query, and Core's fixed-length/idle-gap reads for the
new modes. Query sends TX via `write_all` and `flush` before RX.
Streaming mode routes `send` and `send-file` through Core
`PersistentRuntime` instead. An accepted command's HTTP response remains
`202` even if execution later fails.
Ordinary read timeouts and I/O failures emit `job_finished` with
`state: "failed"`, Common Error category `execution`: `serial_error` for
Serial, `tcp_error` for TCP. A recoverable TCP Read Timeout leaves the
Session available. TCP EOF, Reset, fatal Read, Write or Flush failure also
closes the Session and causes Worker fatal cleanup / failed summary / exit 3,
without implicit retry. Other ordinary job failures keep the Worker available. A
confirmed ordinary Receive or Query `Error::Timeout` keeps the existing
`serial_error` / `tcp_error` code and adds
`error.details.reason: "read_timeout"`; other errors do not use this reason.
Partial RX supplied by Core appears as `partial_hex` and `partial_bytes`
(including an empty value for a zero-byte read timeout, and the accumulated
bytes when a TCP delimiter Receive/Query reaches EOF early; that failure
remains fatal `tcp_error`, without a `read_timeout` reason. Non-TCP
delimiter EOF reports no partial fields). For an ordinary
Worker Receive/Query with a multi-read completion mode, confirmed Read Timeout
or ReadLimitExceeded consumes only the partial bytes already reported from
the `SerialSession` internal RX buffer. Unreported trailing Session bytes and
unread OS/device RX are retained. Delayed bytes from a prior operation may
therefore appear in a later Receive/Query. This does not change the Core
`read_until` / Sequence retry behavior. Legacy single-read Receive timeout
still reports the partial fields with empty values: `partial_hex: ""` and
`partial_bytes: 0`. ReadLimitExceeded always fails the Job.
For `run-sequence`, the same runner thread executes the existing Core
`StepRunner` on the persistent session. Its success result uses the same
`step_results` and logical `transcript` machine representation as one-shot
`sequence run --json`. A Step failure emits `job_finished` with
`state: "failed"`, Common Error code `sequence_execution_error`,
`exit_code: 3`, `step_id`, completed `step_results`, and completed `transcript`.
When Core supplies partial RX,
`partial_hex` and `partial_bytes` are also present. In ordinary mode, nonfatal execution failure leaves the Worker ready for
another command. Fatal TCP transport failures terminate the Worker as described
above. In Streaming mode, an I/O Owner failure ends monitoring and fails the
Worker rather than leaving the stream healthy. The single active slot and
busy rejection apply to `run-sequence` and all other commands alike.

## Raw binary file sending

Submit a Worker-local path through the existing `POST /command` envelope:

```json
{
  "schema_version": 3,
  "command": "send-file",
  "arguments": { "path": "C:\\TestData\\payload.bin" },
  "job_id": "send-file-001"
}
```

`arguments` accepts only `path`, a string that is not empty or
whitespace-only and contains an absolute local file path. Relative paths,
wrong types, embedded NULs, and unknown fields return HTTP `400` without
creating a job. On Windows, drive
paths (including verbatim drive paths) are accepted; UNC shares and device
namespace paths are rejected. The file must exist on the Worker host and be
accessible under the Worker's operating-system permissions. There is no
upload endpoint, path expansion, or file snapshot. Do not modify the file
while sending; a local path is not an access-control sandbox or a guarantee
that a mapped drive or symbolic link points to local storage.

Syntactically valid paths return HTTP `202`. Only the runner opens the file,
checks metadata and reads it; nonexistent, inaccessible, non-regular, empty,
or unreadable files fail as `job_finished`, `state: "failed"`, with Common
Error code `file_error`.
Every extension is raw binary: no decoding, hex conversion, line-ending
conversion, or appended bytes occur. The runner uses one fixed 4 KiB buffer and reads chunks of up to 4096 bytes
until EOF. In ordinary mode, it calls Core `SerialSession.write_all()` and
`flush()` directly; in Streaming mode, it submits each chunk to the sole Core
I/O Owner via `PersistentRuntime.send()`, which writes and flushes it. The
runner never holds the State mutex during file or serial I/O. There are no
progress events, retransmissions, retries, or delivery acknowledgments. The 16 MiB HTTP body limit is unchanged.

Success is one `job_finished` event with `state: "succeeded"`, `ok: true`,
`error: null`, and, for example, this `result`:

```json
{ "file_bytes": 20971520, "bytes_written": 20971520 }
```

`file_bytes` is the regular file's size from the initial opened-file metadata,
not a snapshot or a promised transfer length. Reads continue to EOF; changes
or truncation during transmission may make `bytes_written` differ from
`file_bytes`. `bytes_written` counts only chunks whose entire Write and Flush
both succeeded. It confirms Worker-side completion, not device receipt or
processing. A failed Write or Flush may have sent some bytes, but no bytes
from that unconfirmed chunk enter the count.

Failures use `job_finished` with `state: "failed"`, `ok: false`,
`exit_code: 3`, `error`, `message`, and `result`. Its `result` always contains
`bytes_written` and includes `file_bytes` only after regular-file metadata
was obtained. For example, a stop after one confirmed chunk may report:

```json
{
  "state": "failed",
  "ok": false,
  "error": {
    "category": "execution",
    "code": "stopped_by_request",
    "message": "send-file stopped by request",
    "details": {}
  },
  "message": "send-file stopped by request",
  "result": { "file_bytes": 20971520, "bytes_written": 4096 }
}
```

| Outcome | Terminal event / state | Common Error code |
| --- | --- | --- |
| EOF after all read chunks were written and flushed | `job_finished` / `succeeded` | none |
| Stop before sending or before a remaining chunk | `job_finished` / `failed` | `stopped_by_request` |
| File open, metadata, empty-file, or read failure | `job_finished` / `failed` | `file_error` |
| Serial Write or Flush failure | `job_finished` / `failed` | `serial_error` |
| TCP Write or Flush failure | `job_finished` / `failed` and Worker fatal cleanup | `tcp_error` |

Results, status, and JSONL never contain the file payload or a complete
`tx_hex`. The transfer buffer and counters have bounded memory usage. The
existing `loopback-v1` SimulationTransport still captures TX and retains
pending RX in memory; its storage grows with bytes sent. Use small simulation
files for loopback checks. Large-file validation uses a bounded test transport
that checks byte order without accumulating TX or RX. Live transmission does
not retain the complete payload.

`POST /stop` accepts an empty body, `{}`, or an object containing only optional
`schema_version: 3` (exact integer token) and `reason` (string). Unknown fields
and invalid types return HTTP `400`, `status: "error"`, with a validation
Common Error and no stop side effects. Success remains HTTP `200`, with
`schema_version: 3`, `run_id`, `status: "accepted"`, and `error: null`.
Acceptance does not establish job or cleanup completion.
Repeated calls cause no duplicate stop side effects and succeed while the
endpoint is reachable. New commands are rejected. An active `send`, `receive`, `query`,
or `run-sequence` is allowed to finish or time out before the runner and
control plane close. The session is then
dropped and a final summary is emitted. Stop performs no device-specific
command, reset, RX clear, or output-off action. Normal stop exits `0`.
`/stop` does not interrupt an active Sequence; it waits for the currently
admitted job to terminate under existing StepRunner/Serial timeout semantics.

For `send-file`, stop is cooperative: it is checked before file access and at
each chunk boundary before Write. Already started file/serial I/O is allowed
to return; stop cannot forcibly interrupt a blocking read, Write, or Flush.
After the current chunk completes, the runner reads the next chunk to resolve
EOF before checking stop. No remaining chunk is sent once stop is observed.
EOF after a successful final Flush remains `job_finished`, even if stop
arrived during that Flush; this also applies to exact multiples of 4096
bytes. A remaining chunk instead produces `stopped_by_request` with confirmed
partial bytes. An actual file error remains `file_error`; device I/O errors use `serial_error`
for Serial or `tcp_error` for TCP, even when stop is also pending. Each admitted job emits exactly one terminal
event. Stopped or failed file jobs count as ordinary job failures; successful
Worker cleanup still emits a normal summary and exits `0`. Stop is not job
cancellation. The other commands' stop behavior remains unchanged.

## Runtime JSONL

Worker stdout contains only JSON object lines. Human diagnostics go to
stderr. Every runtime event has `event`, exact integer `schema_version: 3`,
the same non-empty `run_id`, and ISO 8601 `timestamp_utc`. `ready` includes
absolute endpoint URLs, `service: "serial-tool"`, `mode`, `transport`, and
the applicable `serial_settings` or `tcp_settings` plus the Serial live `port`
or simulation profile, and runtime `features`. Serial-specific `job_accepted`
and `job_started` are non-terminal. Every normally controlled job termination
emits exactly one `job_finished` with `worker_job_id`, `command`, `job_id`,
`state`, `ok`, `result`, and `error`. Success uses `state: "succeeded"`,
`ok: true`, and `error: null`. Failure uses `state: "failed"`, `ok: false`,
`exit_code: 3`, and a Common Error of category `execution`; `result` is null
when there is no domain result. Existing top-level `message`, `partial_hex`,
`partial_bytes`, `step_id`, `step_results`, and `transcript` diagnostics are
retained when available. `job_failed` is no longer emitted.

Other events are `stop_requested`, `error`, and final `summary`. Startup
validation errors have `scope: "request"`, `fatal: false`, category
`validation`, and exit `2`. Fatal Worker errors have `scope: "worker"`,
`fatal: true`, category `worker`, and code `runtime_error`; they emit a failed
summary and exit `3`. Early failures may omit `ready`.

If Worker stdout becomes unavailable (for example, the reader closed the
pipe), the Worker does not panic: it stops accepting new jobs, does not start
a job whose `job_accepted`/`job_started` event could not be delivered, does
not resend TX, releases the Session and control port, reports a diagnostic
on stderr, and exits `3`. A JSONL terminal or summary that cannot be
delivered is not retried through the broken pipe, so consumers must not
treat its absence as permission to resend. Once the stdout failure is
known, later `error`, stream-ended, and summary events are not written to
the broken pipe again. A Streaming RX output failure is recorded the same
way immediately: new commands are rejected, a queued job does not start,
and an in-progress send-file stops at its next chunk point without
resending bytes already written. If `job_accepted` cannot be delivered after the job
has been queued, the command returns HTTP `500` with `worker_job_id: null`
and the job never starts, so no TX is sent; internally the job is still
counted in the accepted and failed totals, and `last_job` records its
synthesized failed terminal, keeping the counts consistent. This is the
exception to the rule above that error responses create no job. A startup
validation error that cannot be delivered is the other exception: it
retains exit `2` instead of `3`.

Summary reports `ok`, `fatal_error` (Common Error or null), intended `exit_code`,
and accepted, succeeded, and failed counts. Ordinary job failure does not make
the summary fatal. Consumers must drain stdout to EOF and observe actual
process exit, retaining any later error or cleanup evidence. Stop acceptance,
summary, or EOF alone does not prove successful shutdown. An already confirmed
job result survives later Worker failure. Session close and cleanup order are
unchanged; no extra device I/O is performed to collect shutdown evidence.
