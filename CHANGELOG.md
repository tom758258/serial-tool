# Changelog

## Unreleased

### Fixed

- Updated the Desktop Tauri dependencies (tauri 2.13.1, @tauri-apps/api
  2.13.0) to pick up the upstream Windows multi-resolution ICO handling
  fixes, so the running window and taskbar icons use a properly sized
  image instead of upscaling the smallest ICO entry. Icon assets are
  unchanged.

## 1.0.0

### Added

- First stable Windows-first release of the Rust Core, CLI/Worker, and
  Tauri 2 + React Desktop, distributed as two standalone Windows EXEs.
- Raw UART/COM and TCP **client** byte communication, Terminal, Auto TX,
  send-file, persistent session RX, and cooperative operation handling.
- Sequence v1 editor, validation, execution, and structured results,
  including raw `send_file` steps with 4096-byte chunked writes and transfer summaries.
- Ordinary Worker Receive (`single`, `delimiter`, `fixed`, `idle`) and Query
  (`delimiter`, `fixed`, `idle`) completion modes, including bounded reads and
  reported partial RX on failure.
- `loopback-v1` simulation and streaming Worker `periodic-rx-v1` simulation.
- Machine-readable CLI/Manifest schema 2 and Common Worker Protocol v3-only
  HTTP/JSONL, including asynchronous jobs and optional one-stream RX capture.
- English/Traditional Chinese Desktop UI, bilingual root documents,
  component/operator guides and offline Desktop/CLI Help, and
  System/Light/Dark Desktop themes.
- MIT licensing, third-party notices, and optional full hardware-free
  `release-acceptance`, run locally in PowerShell or in the existing manual
  Windows Build Action.
  Acceptance packages a versioned candidate, SHA-256 checksums, and separate
  JSON/Markdown evidence without automatically publishing a GitHub Release.

### Known Limitations

- TCP is a raw client transport; no device-transport server, application
  framing, automatic reconnect/replay, or device-specific protocol decoder
  is provided. The Worker's local HTTP control plane is separate.
- The Windows Desktop needs the system WebView2 Runtime. Release acceptance
  does not establish real COM/TCP hardware compatibility or GUI behavior.
- Serial Tool is an execution/communication tool, not an orchestrator or
  persistent run-history database.
