# Serial Tool Desktop

The Windows-first Desktop uses Tauri 2, React, TypeScript and Vite. This README documents setup, implementation boundaries, and maintainer-facing behavior. For everyday operations, use the [Desktop User Guide](USER_GUIDE.md).

## Setup

- **Prerequisites:** Install Rust 1.94 or newer (required by the locked Desktop dependencies, currently Tauri 2.13), Node.js, npm, and the platform prerequisites for Tauri 2. CI uses Node.js 24, and the Rust crates use edition 2024. On Windows, Desktop uses the system Microsoft Edge WebView2 Runtime.
- **Startup check (Windows):** Serial Tool checks for a usable runtime before creating a Tauri window.
- **Missing runtime (Windows):** If unavailable, a native Windows warning offers Yes to open the [official Microsoft WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/) or No to close Serial Tool. Neither choice creates an application WebView.
- **Installation (Windows):** Serial Tool does not bundle, download, or automatically install WebView2. Install the runtime, then restart Serial Tool.
- **Other startup errors (Windows):** If the check passes but Desktop initialization still fails, a native startup-error dialog shows the Tauri error details.

From `apps/desktop`:

| Task | Command |
| --- | --- |
| Install locked frontend dependencies | `npm ci` |
| Start source-mode Desktop | `npm run tauri -- dev` |
| Frontend checks | `npm test`, `npm run typecheck`, `npm run build` |
| Build without an installer | `npm run tauri -- build --no-bundle` |

The Tauri crate at `apps/desktop/src-tauri` has its own `Cargo.lock`.
From the repository root:

```sh
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Follow [AGENTS.md](../../AGENTS.md): run the relevant focused checks first, then the applicable baseline.

## Frontend, locale, and contracts

- `apps/desktop/src/` owns React UI, Terminal/Sequence presentation, and `en`/`zh-TW` translation.
- `apps/desktop/src-tauri/` is a **separate** Cargo workspace and a thin adapter over `serial-tool-core`. It does not run device I/O through CLI or Worker.
- Language choices are persisted under `serial-tool.locale`; System/Light/Dark appearance uses the independent `serial-tool.theme` preference. Switching locale does not recreate the session, clear the transcript, rewrite Sequence JSON, or change exported bytes.
- Core/CLI/Worker raw diagnostics and machine payloads are not localized. See [operator usage](USER_GUIDE.md), [repository layout](../architecture/monorepo-layout.md), and [contracts](../contracts/).

## Ownership

- **Adapter:** Tauri commands and the Desktop backend are thin adapters for Core's shared persistent runtime, including conversion to the existing UI event and result DTOs.
- **I/O ownership:** One Core owner thread holds the connected `SerialSession` for UART, TCP or Simulation. It handles manual sends, periodic scheduling, continuous RX, Sequence runs, and disconnect commands.
- **Continuous RX:** The monitor checks the session's buffered byte count and the transport's pending RX count before reading, with a short wait between empty polls. Commands are checked before the next monitor read.
- **Sequence:** `StepRunner` runs synchronously on the same owner, so the monitor cannot read while a Sequence runs. After success or a non-fatal failure, continuous RX monitoring resumes; a fatal I/O error (such as a read, write, or flush failure) ends the connection instead.
- **Busy behavior:** Core rejects manual Send, Auto TX, and Sequence as Busy while another send, Auto TX, or Sequence is accepted or running; conflicting requests are not queued for later execution.
- **Boundaries:** The configured connection I/O timeout remains unchanged. Desktop does not use the CLI, Worker, HTTP, or persistent run data.
