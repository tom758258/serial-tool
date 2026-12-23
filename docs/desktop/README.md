# Serial Tool Desktop

Serial Tool Desktop is the Windows-first Tauri 2, React, TypeScript and Vite application. This README documents developer setup, integration and runtime boundaries. For everyday operation, see the [Desktop User Guide](USER_GUIDE.md).

## Quick Navigation

- [Purpose and Architecture](#purpose-and-architecture)
- [Package and Entry Points](#package-and-entry-points)
- [Frontend Module Ownership](#frontend-module-ownership)
- [Environment and Installation](#environment-and-installation)
- [Start the Desktop](#start-the-desktop)
- [Windows Desktop](#windows-desktop)
- [User Interface Overview](#user-interface-overview)
- [Execution Modes](#execution-modes)
- [Connection Settings](#connection-settings)
- [Basic Workflow](#basic-workflow)
- [Terminal](#terminal)
- [Auto TX](#auto-tx)
- [Send File](#send-file)
- [Continuous RX and Display](#continuous-rx-and-display)
- [Sequence](#sequence)
- [Data Export](#data-export)
- [Runtime and State Management](#runtime-and-state-management)
- [Disconnect and Cleanup](#disconnect-and-cleanup)
- [Tauri Command Reference](#tauri-command-reference)
- [Channels, Events and Results](#channels-events-and-results)
- [Localization and Appearance](#localization-and-appearance)
- [Offline Help](#offline-help)
- [Development and Build](#development-and-build)
- [Testing and Validation](#testing-and-validation)
- [Safety and Limitations](#safety-and-limitations)
- [Troubleshooting](#troubleshooting)
- [Documentation Map](#documentation-map)

## Purpose and Architecture

Desktop is a Tauri 2 + React/TypeScript/Vite adapter directly over `serial-tool-core`. It owns the native UI and operator interaction, not a second transport engine. Unlike the Python tools' WebUI, no local HTTP server or CLI/Worker subprocess is used for device I/O. Browser-only Vite is a development view, not a standalone working serial application.

## Package and Entry Points

| Path | Responsibility |
| --- | --- |
| `apps/desktop/package.json` | npm scripts, locked frontend dependencies |
| `apps/desktop/src/main.tsx` | React bootstrap and i18n provider |
| `apps/desktop/src/App.tsx` | UI composition and operation state |
| `apps/desktop/src/SequenceEditor.tsx` | Sequence editor |
| `apps/desktop/src-tauri/Cargo.toml` | Separate Rust package, direct Core dependency |
| `apps/desktop/src-tauri/src/main.rs` | Tauri startup, commands, dialogs and shutdown |
| `apps/desktop/src-tauri/src/runtime.rs` | SessionManager, DTO adaptation and close coordination |
| `apps/desktop/src-tauri/src/webview2.rs` | Windows WebView2 preflight |
| `apps/desktop/src-tauri/tauri.conf.json` | Window, frontend build and bundle configuration |

Rust package `serial-tool-desktop`, Windows executable `Serial Tool.exe`. The Tauri crate has its own Cargo workspace and lockfile.

## Frontend Module Ownership

| Module under `apps/desktop/src/` | Ownership |
| --- | --- |
| `main.tsx` | React entry and provider |
| `App.tsx` | Connection mode/settings, notices, Terminal, current Sequence/last result and explicit export |
| `SequenceEditor.tsx` | Draft tree editor, transport mismatch and settings presentation |
| `model.ts` | DTO types, numeric validation, Sequence helpers, byte/text presentation |
| `i18n/` | English and Traditional Chinese catalogs/provider/locale persistence |
| `styles.css` | UI layout, light/dark presentation |

The frontend invokes native commands; Core owns device state, I/O errors, sequence validation and execution. Frontend validation improves feedback but does not replace backend validation.

## Environment and Installation

Install Rust 1.94 or newer (locked Desktop dependencies, currently Tauri 2.13), Node.js, npm and the Tauri 2 platform prerequisites. CI uses Node.js 24; Rust packages use edition 2024.

From `apps/desktop`:

```sh
npm ci
```

Use the lockfile; no Python, Electron or FastAPI setup is needed. Windows uses the system-provided Microsoft Edge WebView2 Runtime.

## Start the Desktop

From `apps/desktop`, run:

```sh
npm run dev
npm run tauri -- dev
```

These are alternatives: `npm run dev` starts Vite only (`http://localhost:5174`); stop it before launching Tauri dev, which runs its own Vite command. Controls requiring IPC/dialogs or the native backend do not function in Vite-only browser mode.

## Windows Desktop

- **Runtime check:** before creating the Tauri window, preflight checks for WebView2.
- **Missing runtime:** native Windows dialog offers Yes to open [Microsoft's WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/) or No to exit. Neither choice creates an application WebView.
- **Installation:** no bundled download, automatic install or runtime packaging; install then restart.
- **Other startup errors:** a native dialog shows the Tauri error if setup passes but initialization fails.
- **Distribution:** `scripts/build-all.ps1` produces `dist/windows-x64/serial-tool.exe` and `dist/windows-x64/Serial Tool.exe` from their respective Cargo release outputs. Desktop does not launch the CLI executable to operate the connection.

The source-mode Tauri build and normal Windows bundle builder are not release acceptance. See the root README for the separately managed packaging gate.

## User Interface Overview

| Region | Function |
| --- | --- |
| Header | Language, appearance and offline Help; version when native available |
| Connection panel | Live/Simulation, UART/TCP, resource, settings, connect/disconnect |
| Terminal tab | Manual text/hex, raw file, Auto TX, retained TX/RX view and export |
| Sequence tab | Draft editing, load/save/validate/run, transport setting comparison |
| Last run panel | Completed steps, failure, partial bytes and transcript; explicit result export |
| Notices | Operation result or error with raw backend details |

Operator steps and screenshots belong to the [Desktop User Guide](USER_GUIDE.md).

## Execution Modes

| Mode | UART | TCP |
| --- | --- | --- |
| Live (initial UI mode) | Explicit COM selection and line settings | Explicit host/port and timeouts |
| Simulation | In-memory loopback, logical line settings | In-memory loopback, timeout settings only |

Desktop UI/IPC uses `live` and `simulation` (not CLI `simulate`). Simulation disables physical resource selection; there is no periodic-rx-v1, Worker streaming or Dry-run execution mode in Desktop. Sequence Validate is a separate no-I/O operation. Simulation has no DNS/socket or hardware connection.

## Connection Settings

### UART / COM

| UI / DTO field | Default | Validation |
| --- | --- | --- |
| Port / `port` | Empty | Live selection required; simulation backend substitutes "simulation" |
| Baud / `baud_rate` | 115200 | Decimal positive integer, u32 maximum 4294967295 |
| Data bits / `data_bits` | 8 | 5, 6, 7, 8 |
| Parity / `parity` | none | none, odd, even |
| Stop bits / `stop_bits` | 1 | 1, 2 |
| Flow control / `flow_control` | none | none, software, hardware |
| Timeout / `timeout_ms` | 1000 ms | Nonnegative exact JS integer; backend u64; zero driver-dependent |

COM refresh enumerates ports without opening. USB metadata can be displayed. Numeric edit strings are checked without silently rewriting invalid input; backend validates again.

### TCP Client

| UI / DTO field | Default | Validation |
| --- | --- | --- |
| Host / `host` | Empty | Nonempty hostname/IP, no URL for Live |
| Port / `port` | Empty | Positive 1–65535 for Live |
| Connect Timeout / `connect_timeout_ms` | 3000 ms | Positive safe integer (JS), backend u64 |
| I/O Timeout / `io_timeout_ms` | 1000 ms | Positive safe integer (JS), backend u64 |

TCP uses one shared read/write I/O timeout and a separate connect timeout. Simulation submits empty Host and Port 0, validates timeouts, never resolves DNS. Current connection settings remain locked during connection/active work; choose settings before connecting.

## Basic Workflow

1. Select mode and UART/COM or TCP.
2. Set transport parameters; for Live, select an explicitly authorized resource.
3. Connect; successful native invocation establishes the current session. A new connection clears the current Terminal view (failure restores previous history).
4. Choose Terminal or Sequence; validate Sequence transport/settings before execution.
5. Inspect notices, retained results and export explicitly when needed.
6. Stop Auto TX or wait for active work before disconnecting; close the main window to release the session.

The UI keeps drafts and current display state in memory; there is no automatic test-history persistence.

## Terminal

| Input | Behavior |
| --- | --- |
| Text | Exact UTF-8 bytes; no implicit CR/LF |
| Hex | Case-insensitive pairs of digits; ASCII whitespace ignored |
| Send | Nonempty payload; requires connected and not TX-locked |
| Show TX | Filters event presentation, does not change sent bytes or export |
| Clear View | Clears retained UI history only, not hardware/Session RX buffer |

Tauri `send_serial` converts input and Core performs write+flush. Invalid input is rejected before enqueue. A failed send may have partially reached the device, so do not automatically retry.

## Auto TX

| Setting | Meaning |
| --- | --- |
| Source input | Current Text/Hex payload |
| Source file | Selected local raw file path; snapshot loaded when starting |
| Interval | Positive integer ms, initial 1000 |
| Start/Stop | Core periodic runtime; first send immediate, subsequent interval after send+flush |

Continuous RX remains active between sends. The UI locks conflicting TX/Sequence buttons while Auto TX is running; Core independently rejects Busy operations. Stop ends future scheduling, not I/O already in progress. No catch-up sends, progress/resume or automatic retry.

## Send File

Manual Send File uses a native path picker and `send_serial_file`. The backend reads the entire nonempty file as raw bytes and sends through the same Core runtime; no line-ending or hex decoding. Auto TX File similarly loads the entire file once when starting and repeats that snapshot. Empty/unreadable files reject. Sequence `send_file` is different: read at execution in chunks up to 4096 bytes, reports file counts without including the payload in its Transcript. These are not Worker HTTP file uploads.

## Continuous RX and Display

| Display mode | Scope |
| --- | --- |
| Event Hex | TX/RX entries with spaced uppercase hex |
| Event Text | RX decoded UTF-8 with escaped controls; TX remains hex |
| Event Both | RX hex and text; TX remains hex |
| Continuous Text | RX-only stream; LF creates line break, CR omitted, other control characters escaped |
| Continuous Hex | RX bytes joined with single separator across nonempty events |

Desktop RX text decoding keeps decoder state across retained RX events; it is not the CLI's per-event lossy decoding. Invalid UTF-8 may show replacement characters. Raw bytes remain authoritative. No displayed event boundary promises a device frame. Terminal keeps the latest 5000 TX/RX events in memory; export only includes what is still retained. Continuous RX monitor does not read during a Sequence, whose logical result is presented separately.

## Sequence

The editor supports all seven Sequence v1 steps: `send_text`, `send_bytes`, `send_file`, `wait`, `read`, `read_until`, `repeat` (nested). Core supplies the format and validator.

| Action | Behavior |
| --- | --- |
| New | Draft with current selected transport settings and no steps yet |
| Load | Native file dialog, Core validates/normalizes JSON before replacing draft |
| Save | Validate first, then explicitly save normalized v1 JSON |
| Validate | Core parser; no connection, file-step execution or sleeping |
| Run | Connected, no conflicting TX and matching transport/config; executes on owner |

The draft does not contain COM port, TCP Host/Port, Connect Timeout or execution mode. UART six fields or TCP I/O timeout must match the current connection; mismatch disables Run and is also rejected by Core. New draft may be empty, but saved/runnable Sequence is nonempty. During execution the editor is locked; there is no per-step cancel, resume or hidden reconnect.

The current last run retains completed steps and logical TX/RX transcript, and on failure the failing step ID, raw diagnostic, partial RX or file progress when available. The failed step is not a completed result and remaining steps do not run. Use [Sequence Contract](../contracts/serial-sequence-contract.md) for exact format.

## Data Export

| Export | Output | Source |
| --- | --- | --- |
| Terminal log | `.log` | Direction (TX/RX) + spaced uppercase hex, one retained event per line |
| Raw RX | `.bin` | Concatenated retained RX bytes |
| Raw TX + RX | `.bin` | Retained TX/RX bytes in event order; no direction markers |
| Save Sequence | `.json` | Validated normalized Sequence v1 |
| Save Result | `.json` | Current Desktop RunResult pretty JSON plus final newline |

Native save dialog selects a path; cancellation writes nothing. Terminal exports are independent of text/hex display and Show TX filters; they contain retained memory events only, not an unlimited physical capture. Save Result contains Desktop DTO fields, not CLI or Worker machine schema. File contents/logs may be sensitive; no automatic persistence or background upload.

## Runtime and State Management

| State / guard | UI and backend behavior |
| --- | --- |
| disconnected / error | No active send; can attempt explicit connect |
| connecting / disconnecting | Connection settings and conflicting transmit controls locked |
| connected | Can transmit if no Auto TX, pending send or Sequence |
| running | Sequence editor and conflicting TX settings locked |
| Auto TX or pending TX | Conflicting send/run inhibited; Core rejects Busy |
| Connection ID | Old Channel events are ignored after reconnect/failed connection |
| Closing | Backend rejects new connect/send/start/run, coordinates disconnect |

Tauri `SessionManager` wraps Core `PersistentRuntime`, and one connected owner thread services commands, periodic TX and RX. The monitor checks buffered bytes and transport pending RX before reading, waits briefly when empty and considers commands before the next read. A Sequence temporarily owns reads on the same owner. Non-fatal failure resumes monitoring; fatal I/O ends the connection. Busy is an independent backend guard, not a queued request. The UI does not shorten configured I/O timeout.

## Disconnect and Cleanup

- Disconnect uses Core owner shutdown and waits for completion; active blocking write/run can delay it. TCP EOF and fatal read/write/flush errors end the session and are presented as errors; timeout alone need not disconnect.
- Main-window CloseRequested prevents premature close, claims a single cleanup, coordinates connect vs close via the connect gate, disconnects the Session (already disconnected counts as success), closes Help if open and exits. It logs cleanup failure rather than promising successful device termination.
- Closing only Help does not affect communication; Help remaining open must not keep main-window Auto TX alive.
- No device-specific shutdown bytes, immediate abort of a blocking operation, auto-reconnect, generic cancellation or background run history.

## Tauri Command Reference

The following are **internal Desktop IPC** commands, not an external public HTTP API. Tauri implicit application handle and SessionManager state are omitted from frontend arguments. Rust `Result<T, String>` errors reject Invoke; success `Result<(), String>` has no payload.

| Command | Frontend arguments | Result / precondition |
| --- | --- | --- |
| `open_help` | `locale`, `theme` | None; supported language/theme |
| `list_serial_ports` | None | Port DTO array; no device open |
| `connect_serial` | `mode`, `settings`, `events` Channel | None; validated UART, one connection |
| `connect_tcp` | `mode`, `settings`, `events` Channel | None; validated TCP, one connection |
| `disconnect_serial` | None | None; closes either transport |
| `send_serial` | `input`, `format` | None; connected/not busy, nonempty text/hex |
| `start_periodic_serial` | `input`, `format`, `intervalMs` | None; connected/not busy, positive ms |
| `start_periodic_serial_file` | `path`, `intervalMs` | None; file snapshot, connected/not busy |
| `stop_periodic_serial` | None | None; stop periodic work |
| `send_serial_file` | `path` | None; read whole nonempty file, connected/not busy |
| `save_text_file` | `path`, `content` | None; local file write |
| `save_binary_file` | `path`, `bytes` | None; raw byte array write |
| `load_sequence` | `path` | Normalized JSON string; Core validates |
| `save_sequence` | `path`, `json` | None; Core validates before saving |
| `validate_sequence` | `json` | None; no device I/O |
| `run_sequence` | `json` | RunResult; connected, matching settings, not busy |

Connection settings DTO keys are snake_case (see Connection Settings), even though top-level `intervalMs` uses Tauri's camelCase argument mapping. `mode` is live or simulation, `format` text or hex. The internal commands use native dialogs for UI path selection; file access is local, not upload. Tauri converts validation and runtime errors to raw diagnostic strings. Executed Sequence failure can return structured RunResult with status failed; a validation/admission error rejects Invoke instead.

## Channels, Events and Results

### Session Event

Tauri `Channel<Event>` provided at connection is serialized with discriminator `kind` and snake_case values. In TypeScript, `SessionEvent` corresponds to:

| Rust variant | `kind` | Additional serialized fields |
| --- | --- | --- |
| Connected | `connected` | None |
| Disconnected | `disconnected` | None |
| ConnectionError | `connection_error` | `message` string |
| Data | `data` | `direction` ("tx" or "rx"), `bytes` array of integers 0–255 |

Desktop differentiates operation response and events; stale connection-ID messages are discarded. The backend event callback does not give the frontend I/O ownership.

### Result DTOs

| DTO | Fields |
| --- | --- |
| PortDto | `port_name`, `kind`, `vid`, `pid`, `serial_number`, `manufacturer`, `product` (USB metadata nullable) |
| StepResultDto | `step_id`, `kind`, `bytes_written`, `file_name`, `file_bytes`, `requested_duration_ms`, `bytes`, `completed_iterations` (nonapplicable detail fields null) |
| TranscriptDto | `step_id`, `direction`, `bytes` |
| FailedFileDto | `file_name`, `file_bytes` (nullable), `bytes_written` |
| RunResult | `status` (success/failed), `failing_step_id`, `error`, `partial_bytes`, `failed_file` (nullable), `step_results`, `transcript` |

Successful run returns status success; execution failure returns status failed with completed report and available diagnostics. File progress uses confirmed flushed bytes, not a remote ACK. These DTOs intentionally use byte arrays and snake_case field names, not Worker schema 3 nor CLI schema 2 hex fields. There is no persistent run ID/history in Desktop.

## Localization and Appearance

English and Traditional Chinese catalogs (`en`, `zh-TW`) affect presentation only. A saved valid `serial-tool.locale` preference takes precedence; initial locale detection recognizes zh-TW/zh-Hant and otherwise uses English. Independent `serial-tool.theme` preference supports System/Light/Dark (System follows OS preference). Storage failures do not prevent use. Locale/theme changes do not reconnect, clear retained transcript, rewrite Sequence JSON or change exported bytes. Core/CLI/Worker raw diagnostics and machine payloads are not localized.

## Offline Help

`open_help` opens embedded `help/desktop.html` or `help/desktop.zh-TW.html` with system/light/dark query preference in a dedicated Tauri window. Reopening the same language/theme focuses the existing Help without unnecessary reload; selecting different language/theme when opening Help navigates to that asset. No network is needed. Closing Help alone leaves the connection unchanged. Guides and Help generation stay separately owned; see [Help documentation](../help/README.md).

## Development and Build

From `apps/desktop`:

| Task | Command |
| --- | --- |
| Install locked dependencies | `npm ci` |
| Vite-only view | `npm run dev` |
| Tauri Desktop development | `npm run tauri -- dev` |
| Frontend tests | `npm test` |
| Type checking | `npm run typecheck` |
| Frontend assets | `npm run build` |
| Native build without installer | `npm run tauri -- build --no-bundle` |

Vite build outputs `apps/desktop/dist/`, not an executable. Tauri uses these assets and its own Cargo workspace; the Windows native release output is `apps/desktop/src-tauri/target/release/Serial Tool.exe`. The repository Windows builder uses `npm run tauri build -- --no-bundle -- --locked` and copies both EXEs into the distribution.

## Testing and Validation

Follow [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md). For relevant Desktop changes, from `apps/desktop`:

```sh
npm ci
npm test
npm run typecheck
npm run build
```

From repository root (after frontend assets are built):

```sh
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Use focused affected tests first. Rust/Tauri and frontend checks, actual native GUI, and Windows release acceptance are different evidence. A Vite-only browser render or successful build cannot establish native operation; hardware tests require separate authorization.

## Safety and Limitations

- Only one connected device resource, UART or raw TCP client. No TCP server, device protocol decoder, TLS or auto-reconnect.
- No Worker HTTP server or external IPC contract; the Tauri commands serve the application frontend.
- No database, persistent job history, infinite capture, automatic file retention or arbitrary-rate data capture guarantee. Exported raw bytes may contain sensitive data.
- No per-step cancel or immediate termination of in-flight I/O. A failed write or flush does not prove nothing reached the device.
- Use simulation to inspect operation safely, not as proof of live device behavior.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| No WebView2 / startup failure | Native preflight; install system runtime and restart; inspect raw startup error |
| UI renders but controls fail | Use Tauri dev/native build rather than Vite-only browser |
| Missing COM port / cannot open | Refresh ports; driver/device, permissions and other application usage |
| TCP connection refuses or ends | Host/port, connect and I/O timeouts; EOF is disconnect |
| Connect button disabled | Valid numeric fields, selected Live UART port, idle state |
| Send/Run unavailable | Connected, no Auto TX or active TX, matching Sequence settings |
| Text/Hex unexpected | Exact raw input and display mode; no implicit line ending |
| File send or save failure | Local path, file readability/nonempty for send, destination permissions |
| Last Run failed | Read failing Step ID, partial bytes/file progress and raw error |
| Stop/close takes time | Existing blocking I/O or Sequence may need to finish; do not infer successful cleanup from close request |

## Documentation Map

- [Desktop User Guide](USER_GUIDE.md)
- [Project README](../../README.md)
- [Core README](../core/README.md)
- [CLI README](../cli/README.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Contracts](../contracts/)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [Testing Guidelines](../testing-guidelines.md)
