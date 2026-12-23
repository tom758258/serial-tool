# Serial Tool Core

`serial-tool-core` is the shared Rust communication and execution library for the CLI/Worker and the Tauri Desktop backend. This is the technical reference for Core ownership, public APIs, communication settings, runtime behavior and validation.

## Purpose and Ownership

| Component | Responsibility |
| --- | --- |
| Core | UART/COM and raw TCP client I/O, configuration, transport, session buffering, simulation, persistent runtime, Sequence validation and execution |
| CLI | Argument parsing, terminal presentation, one-shot result serialization |
| Worker | HTTP control plane, job admission, JSONL lifecycle and Common v3 mapping |
| Desktop | Tauri IPC, React state, localization, dialogs and explicit exports |

Adapters share the same Core rules. Core does not parse CLI flags, implement Worker HTTP/JSONL, render React or manage Tauri windows. It is not a scheduler, workflow engine, database or device-specific protocol implementation.

## Package Contents

Package: `serial-tool-core` (Rust crate import `serial_tool_core`), internal Cargo workspace member, edition 2024.

| Module (under `crates/serial-tool-core/src/`) | Responsibility |
| --- | --- |
| `lib.rs` | Module declarations and public crate surface |
| `config.rs` | Serial/TCP settings, enums and validation |
| `discovery.rs` | Serial port enumeration and device metadata |
| `transport/mod.rs` | Common transport abstraction |
| `transport/serial.rs` | Serialport-backed UART/COM |
| `transport/tcp.rs` | Raw TCP client |
| `transport/simulation.rs` | In-memory loopback and periodic RX simulator |
| `session.rs` | Transport-backed read/write, buffered RX and delimiter/fixed/idle reads |
| `runtime.rs` | Persistent connection, owner thread, periodic TX, continuous RX, admission |
| `step.rs` | Step validator, runner, results and transcript |
| `sequence.rs` | Sequence v1 JSON, transport matching, load/save |
| `error.rs` | Shared errors and partial RX details |

## Adapter Boundary

- One-shot CLI opens a transport for one operation, or validates a plan without opening one.
- Terminal, Auto TX and Desktop use `runtime::PersistentRuntime`; Worker manages its own persistent HTTP/JSONL session and shares Core I/O/StepRunner logic.
- A connected Session has one I/O owner. Continuous RX and `StepRunner` do not compete for reads. Adapters must not introduce redundant readers.
- Core's Rust result types are not the machine JSON schemas. See the adapter's corresponding contract for serialization, command names and lifecycle.

## Public API

The crate root re-exports the common types; the runtime API is under `serial_tool_core::runtime`.

| Public interface | Purpose |
| --- | --- |
| `SerialSettings`, `TcpSettings`, `DataBits`, `Parity`, `StopBits`, `FlowControl` | Typed settings and validation |
| `list_ports()`, `PortInfo`, `PortType`, `UsbInfo` | Enumerate serial ports without opening them |
| `Transport`, `SerialTransport`, `TcpTransport`, `SimulationTransport` | Common byte I/O and transport implementations |
| `SerialSession<T>` | Wrap a transport and own the RX buffer |
| `runtime::PersistentRuntime`, `Mode`, `Event`, `RuntimeError` | Connected session operations and notifications |
| `Sequence`, `SequenceSerialConfig`, `SequenceTcpConfig`, `SequenceTransport`, `SequenceError` | Typed Sequence v1 model, validation and persistence |
| `StepId`, `InvalidStepId`, `Step`, `StepKind`, `validate_steps`, `ValidationError`, `ValidationReason`, `MAX_READ_BYTES` | Validate defined steps before execution |
| `StepRunner`, `RunReport`, `RunError`, `ExecutionFailure`, `FileTransfer`, `StepResult`, `StepOutcome` | Execute and report completed work and failure |
| `Direction`, `Transcript`, `TranscriptEntry`, `Error` | Logical byte evidence and errors |

## Transport Architecture

| Transport | Open/connect | Raw I/O |
| --- | --- | --- |
| Serial | `SerialTransport::open` with `SerialSettings` | Driver-backed UART |
| TCP | `TcpTransport::connect` with `TcpSettings` | TCP byte-stream client |
| Simulation | `SimulationTransport` constructors | In-memory bytes, no physical resource |

All transport implementations use the shared read, write and flush boundary. TCP supports IPv4, IPv6 and hostnames, not TCP server mode, TLS, framing, application protocol decoding or auto-reconnect. Serial device availability depends on the OS/driver. A successful open is not device protocol verification.

## UART / COM

Core's `SerialSettings` has no implicit default constructor. CLI and Desktop provide their own input defaults; Sequence v1 requires explicit line settings.

| Field | Core admission | CLI default | Desktop initial value |
| --- | --- | --- | --- |
| `port` | Nonempty name for connection | Required live | Empty, choose a port |
| `baud_rate` | Positive `u32` | Required | 115200 |
| `data_bits` | 5, 6, 7, 8 | 8 | 8 |
| `parity` | none, odd, even | none | none |
| `stop_bits` | 1, 2 | 1 | 1 |
| `flow_control` | none, software, hardware | none | none |
| `timeout` | Duration for driver I/O | 1000 ms | 1000 ms |

The UART timeout can be zero; driver behavior determines its actual meaning. A baud value accepted by Core may still be unsupported by a specific driver or device. Discovery includes USB VID/PID and optional identity strings but does not open the port or verify device compatibility.

## TCP Client

| Field | Admission | `TcpSettings::default()` / adapter timeout defaults |
| --- | --- | --- |
| `host` | Nonempty IP or hostname, not URL | Empty (supply live) |
| `port` | 1–65535 for Live | 0 (supply live) |
| `connect_timeout` | Positive integer milliseconds | 3000 ms |
| `io_timeout` | Positive integer milliseconds | 1000 ms |

Connect and I/O timeouts are distinct. The single I/O timeout is used for both reads and writes; it is not a whole Sequence deadline. Live connection can resolve a hostname; dry-run and Simulation do not resolve DNS or open sockets. TCP Simulation validates the timeout settings without requiring a host or port.

A TCP read with EOF is not a timeout. The connection is no longer usable; a delimiter read may retain partial bytes as failure evidence. A write or flush error does not establish that no bytes reached the remote peer.

## Session and Raw I/O

| Method on `SerialSession<T>` | Behavior |
| --- | --- |
| `new(transport)` | Create one buffered Session |
| `write_all(bytes)`, `flush()` | Write raw bytes and flush explicitly |
| `read(buffer)` | Return buffered data first, otherwise read from transport |
| `read_until(delimiter, max_bytes)` | Read through delimiter, retaining trailing bytes |
| `read_fixed_length(expected_bytes)` | Require the exact byte count |
| `read_until_idle(idle_gap, max_bytes)` | Complete on quiet gap after data, with byte cap |
| `consume_reported_rx(partial)` | Consume matching already-reported partial RX |
| `buffered_len()`, `discard_buffered_rx()`, `transport()` | Buffer inspection, explicit discard and transport access |

Read limits are positive, with StepRunner/adapter maximum `MAX_READ_BYTES = 1048576`. The delimiter is included in a successful delimiter read. Multi-read timeout or limit failures can provide partial bytes; not all buffered bytes have necessarily been reported. Use the specific adapter contract for partial-consumption semantics.

Raw bytes are authoritative. Core does not append line endings or convert raw data to text. UTF-8/Hex presentation and user-selected line endings belong to adapters.

## Persistent Runtime

The runtime owns a Session for the lifetime of a connected UART, TCP or Simulation connection:

1. Validate settings and connect the selected transport.
2. Start one owner thread and emit `Connected`.
3. Reserve exclusive send/periodic/Sequence operations before admission.
4. Process commands and read available RX on that same owner.
5. Stop periodic work or disconnect, release the connection and emit `Disconnected`; fatal I/O also emits `ConnectionError`.

| Runtime method | Purpose |
| --- | --- |
| `connect`, `connect_tcp` | Select Live or loopback Simulation |
| `connect_simulation`, `connect_tcp_simulation` | Supply a SimulationTransport explicitly |
| `send` | Send and flush once |
| `start_periodic`, `stop_periodic` | Start or stop repeated payload |
| `run` | Validate/match Sequence and run on owner |
| `disconnect` | Request disconnect and join owner |

Event callbacks run on the owner thread and must return promptly without calling blocking runtime methods.

## Continuous RX and Auto TX

The monitor checks Session buffer and transport pending RX before reading; it polls with a short wait when empty. Commands are considered before the next monitor read.

| Operation | While idle | While Send / file TX | While Auto TX | While Sequence |
| --- | --- | --- | --- | --- |
| Manual Send or Send File (adapter) | Accepted | Busy | Busy | Busy |
| Start Auto TX | Accepted | Busy | Busy | Busy |
| Run Sequence | Accepted | Busy | Busy | Busy |
| Continuous RX monitor | Active | Same owner, resumes between work | Active between writes | Suspended until completion |
| Stop Auto TX | No new TX | Owner processes request | Stops periodic scheduling | May wait for owner |
| Disconnect | Release session | Waits for owner | Ends loop | Waits for current Sequence |

A conflicting send/run is rejected, not queued. Auto TX sends its first payload immediately; the interval is a positive integer in milliseconds measured after completion of each send/flush. Missed intervals are not caught up. Non-fatal Sequence failures resume monitoring, while fatal read/write/flush or disconnect errors end the connection. No per-step immediate cancellation, retry or resume is provided.

## Simulation

| Profile | Behavior |
| --- | --- |
| `loopback-v1` | Echo transmitted raw bytes without COM or TCP socket access |
| `periodic-rx-v1` | Incrementing four-byte big-endian counter approximately every 100 ms; no TX echo |

| Entry point | Loopback | Periodic RX |
| --- | --- | --- |
| Terminal / Auto TX / Sequence run | Yes | No |
| Desktop Simulation | Yes | No |
| Ordinary Worker | Yes (buffer for later reads) | No |
| Streaming Worker | Yes (emit RX events) | Yes |
| One-shot send/receive/query | No Simulation mode; use dry-run | No |

Core simulator implementations are reusable, but the adapter's advertised support is authoritative. Simulation does not qualify Live hardware behavior.

## Sequence and Step Runner

Sequence v1 uses exact integer `sequence_version: 1`, `transport: {type, settings}` and nonempty `steps`. The legacy root `serial` is not supported; unknown fields at root/transport/settings are rejected. UART stores six line settings, TCP only `io_timeout_ms`. Files never store COM port, TCP Host/Port, connect timeout, execution mode or Simulation Profile.

| Step | Required fields | Execution |
| --- | --- | --- |
| `send_text` | `text` | Exact UTF-8, no implicit line ending |
| `send_bytes` | `hex` | Exact raw bytes |
| `send_file` | `path` | Absolute local disk file; stream raw at execution |
| `wait` | `duration_ms` | Nonnegative integer ms |
| `read` | `max_bytes` | One bounded read |
| `read_until` | `delimiter_hex`, `max_bytes` | Read through delimiter, including it |
| `repeat` | `count`, `steps` | Positive count, sequential nested steps |

- IDs are unique over the entire tree and use lowercase ASCII letters/digits with nonempty hyphen-separated segments. Empty sends/delimiters, invalid Hex, invalid step IDs or read bounds reject validation.
- Load/Save/Validate check path syntax but do not open a send_file payload source or a device. File steps require an absolute local path on the executing host (Windows rejects UNC and device namespace paths); file must be readable, nonempty and regular at execution.
- StepRunner executes on the existing Session, with no additional I/O owner. File transfer uses one 4096-byte buffer, write+flush per chunk; source file is not snapshotted and should not be modified during transfer.
- UART Sequence settings must match the active six line settings; TCP I/O timeout matches the active TCP configuration. Mismatch is rejected before execution. No implicit reconnection or modification of active connection settings.

## Results and Transcript

| Type | Evidence |
| --- | --- |
| `RunReport` | Completed `step_results` and logical `transcript` |
| `StepResult` / `StepOutcome` | Step ID, byte count, read bytes, requested wait or completed repeat count |
| `TranscriptEntry` | Completed logical TX/RX with step ID and raw bytes |
| `ExecutionFailure` | Failing step ID, preceding report, underlying error and optional file transfer progress |
| `FileTransfer` | File name, initial size if known and confirmed flushed bytes |

Completed child steps appear in execution order. A failed step is not a completed result; later steps do not run. The file-send payload never appears in the Sequence Transcript; completed and failed file transfers report counts rather than file contents. The transcript is logical evidence, not a physical wire capture; confirmed byte counts are not a remote ACK.

## Errors and Cleanup

- `Error` distinguishes invalid configuration, enumeration/open/connect, file, read, write, flush, timeout and read-limit failures. `partial()` reports raw partial RX where available.
- Timeout alone need not invalidate a connection. TCP EOF or fatal I/O follows connection cleanup; monitor stops rather than silently reconnecting.
- `RuntimeError::Busy` rejects overlapping exclusive operations; `Disconnected` means no active owner. Sequence validation and execution errors remain distinct under `RunError`.
- Cleanup stops owner work and releases transport; it sends no device-specific shutdown bytes. Disconnect can wait for active blocking I/O or Sequence. Failed write/flush does not mean zero remote bytes.
- Errors, partial results and cleanup state are mapped by the relevant CLI/Worker/Desktop adapter. Do not infer successful execution just because an adapter returned a structured failure report.

## Development and Validation

From the repository root:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
```

For a focused Core change use `cargo test -p serial-tool-core --locked`; existing tests under `crates/serial-tool-core/tests/` cover transport, session and execution contracts. Default tests use simulation/local sockets without real hardware; do not infer Live coverage. Desktop's separate Cargo workspace is outside these root commands. Follow [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md) for focused scope.

## Documentation

- [Project README](../../README.md)
- [CLI README](../cli/README.md)
- [Desktop README](../desktop/README.md)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Serial CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md)
- [Serial Worker Contract](../contracts/serial-worker-contract.md)
