[繁體中文](README.zh-TW.md)

# Serial Tool

Serial Tool is a Windows-first, Rust-based tool for raw UART/COM and TCP **client** communication. It provides a shared Core, an engineering CLI/Worker, and a Tauri 2 Desktop application. Core remains portable where practical. Linux source checkouts are a development and CI environment, not a packaged product target.

Serial Tool is a communication and execution tool, **not** a device-specific controller, workflow orchestrator, protocol decoder, or test-record database.

## Features

- Connect to COM ports or raw TCP endpoints; transmit and receive exact bytes.
- Send UTF-8 text, hexadecimal bytes, or unchanged raw files; monitor continuous RX.
- Use interactive Terminal and periodic Auto TX on supported Live or Simulation connections.
- Build, validate, load, save, and run Sequence v1 steps: Send Text, Send Bytes, Send File (Raw), Wait, Read, Read Until, and Repeat (Desktop).
- View Terminal traffic in event or continuous RX modes and export available raw bytes or a hex transcript; export the latest Sequence result as JSON (Desktop).
- Use deterministic `loopback-v1` simulation without hardware. The optional `periodic-rx-v1` profile is **only** for Streaming Simulation Workers.
- Integrate a machine-readable local Worker through Common Worker Protocol v3; CLI/Manifest machine output retains its separate schema.
- Ordinary Worker Receive supports `single` (the default), delimiter, fixed-length, and idle-gap RX completion; Query supports delimiter, fixed-length, and idle-gap completion, for Orchestrator; standalone CLI, Desktop, and Sequence commands remain unchanged. See the [Serial Worker Contract](docs/contracts/serial-worker-contract.md).
- Switch the Desktop interface between English and Traditional Chinese, and select System, Light, or Dark appearance.

The TCP connection is a **raw byte-stream client** for device transport: no device-transport TCP server, automatic reconnection, application framing, or device protocol is provided. The Worker's local HTTP control plane is separate from device transport.

## Components

- **Core** (`crates/serial-tool-core`): transport, settings, simulation, persistent session runtime, RX ownership, and Sequence execution.
- **CLI / Worker** (`crates/serial-tool-cli`): command-line operations, interactive terminal, and local HTTP/JSONL Worker adapter over Core.
- **Desktop** (`apps/desktop`): React/TypeScript/Vite interface with a Tauri 2 Rust adapter. It uses Core directly, not the CLI or Worker.

See the [monorepo layout](docs/architecture/monorepo-layout.md) for the two separate Rust workspaces and ownership boundaries.

## Project structure

```text
crates/
  serial-tool-core/        # UART/TCP Core, Simulation and Sequence
  serial-tool-cli/         # CLI and Worker HTTP/JSONL
apps/desktop/
  src/                     # React/TypeScript frontend
  src-tauri/               # Separate Rust/Tauri workspace
docs/
  architecture/ core/ cli/ desktop/ contracts/ help/
scripts/                   # Windows build, release acceptance, Help generator
```

See [Monorepo Layout](docs/architecture/monorepo-layout.md) for ownership, lockfiles, and the full structure.

## Key dependencies

| Component | Purpose |
| --- | --- |
| Rust, serialport | Core and UART/COM communication |
| Clap, Serde/serde_json | CLI arguments and machine-readable data |
| Tauri 2.13 | Windows Desktop shell backed directly by Core |
| React, TypeScript, Vite | Desktop interface and frontend build |
| Microsoft Edge WebView2 Runtime | Must already be installed on Windows; not bundled and not installed automatically |

Exact dependency versions are defined by the Cargo and npm manifests/lockfiles.

## Quick start

### Windows release (x64)

When a Windows release package is available:

1. Extract the package to a folder.
2. Run `Serial Tool.exe` for Desktop, or open PowerShell in that folder and run `.\serial-tool.exe --help` for CLI commands.

- **Package:** two standalone EXEs and license notices under `serial-tool-<version>/` in the ZIP; no installer required.
- **Desktop prerequisite:** Microsoft Edge WebView2 Runtime already installed on the Windows system; it is not bundled and is not installed automatically.
- **Help:** both interfaces include English and Traditional Chinese offline Help.

### Build from source

Install a Rust toolchain supporting edition 2024. From the repository root:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo run -p serial-tool-cli -- list-ports
cargo run -p serial-tool-cli -- send --port COM4 --baud 115200 --hex "AA 55" --dry-run
```

Dry-run validates a supported operation without opening a COM port, TCP socket, or DNS resolution. For a real command, select the correct device and remove `--dry-run`.

### Desktop development

Install Rust 1.94 or newer (required by the locked Desktop dependencies), Node.js/npm, and Tauri 2 platform prerequisites. On Windows, Microsoft Edge WebView2 Runtime must already be installed on the system; it is not bundled and the application does not install it automatically.

```sh
cd apps/desktop
npm ci
npm run tauri -- dev
```

The Desktop supports COM/TCP Live connections and hardware-free loopback simulation. Read the [Desktop User Guide](docs/desktop/USER_GUIDE.md) before operating a device.

## Build

The root Cargo workspace contains Core and CLI; `apps/desktop/src-tauri` is a separate workspace with its own lockfile. To build the Windows CLI and Desktop EXEs without an installer, run `.\scripts\build-all.ps1` in PowerShell on a Windows x64 host from the repository root. It writes the two EXEs to `dist/windows-x64/`. See the [Core](docs/core/README.md), [CLI](docs/cli/README.md), and [Desktop](docs/desktop/README.md) READMEs for component commands.

## Testing and release acceptance

Routine development uses the existing Linux/Windows Rust and Desktop CI. Tests run without physical hardware by default; see [AGENTS.md](AGENTS.md) and [Testing Guidelines](docs/testing-guidelines.md) for focused checks.

**Windows release candidates only:** choose one of these acceptance entry points.

| Entry point | Action |
| --- | --- |
| GitHub Actions | Select **release-acceptance** in the existing manual **Build Windows CLI and Desktop** workflow. Its default **build** mode remains the ordinary build. |
| Local PowerShell | On a Windows x64 host, from a clean, committed HEAD, in PowerShell install the locked Help dependency with `python -m pip install -r scripts/requirements-help.txt`, then run `.\scripts\release-acceptance.ps1`. |

**Before building,** the script checks source and locked versions, then runs the Core/CLI/Worker, Tauri, Desktop frontend, Offline Help, and package checks once without hardware.

**Building:** after the tests pass, `build-all.ps1` builds the two release EXEs once into `dist/windows-x64/`, and acceptance stages them into the release ZIP.

**After packaging,** acceptance verifies the ZIP contents, checks the extracted CLI for an embedded icon and matching Windows file and product versions, and exercises the extracted CLI and a Worker loopback query through a clean shutdown. The workflow verifies the report and the SHA-256 hashes of both the release ZIP and `checksums.txt` before uploading the same candidate files.

| Output | Location or contents |
| --- | --- |
| Release ZIP | `serial-tool-<version>-windows-x64.zip` in its own ignored candidate directory under `release/`. The ZIP contains both EXEs and license notices under `serial-tool-<version>/`. |
| SHA-256 checksum | `checksums.txt` next to the release ZIP. |
| PASS/FAIL report | `report.json` and `summary.md` under `reports/release-acceptance/<run>/`, with tool versions, test outcomes, step durations, and the SHA-256 hashes of the release ZIP and `checksums.txt` when available. |
| Actions candidate artifact | Named `serial-tool-release-acceptance-<short-commit>` (GitHub downloads it as `serial-tool-release-acceptance-<short-commit>.zip`), containing the accepted ZIP and checksum. |
| Actions acceptance evidence | Separate run-specific artifact. |

Acceptance does not test real COM devices, external TCP equipment, or GUI interaction, and does not create a tag or GitHub Release.

## Documentation

- [Core README](docs/core/README.md)
- [CLI README](docs/cli/README.md)
- [CLI User Guide](docs/cli/USER_GUIDE.md)
- [Desktop README](docs/desktop/README.md)
- [Desktop User Guide](docs/desktop/USER_GUIDE.md)
- [Offline Help maintenance](docs/help/README.md)
- [Contributing Guide](docs/CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

### Engineering references

- [Repository architecture](docs/architecture/monorepo-layout.md)
- [Serial CLI JSON/JSONL contract](docs/contracts/serial-cli-jsonl-contract.md)
- [Serial Worker contract](docs/contracts/serial-worker-contract.md)
- [Serial Sequence contract](docs/contracts/serial-sequence-contract.md)
- [Orchestrator integration contract](docs/contracts/serial-orchestrator-workflows.md)
- [Contracts directory](docs/contracts/), including the shared Common contracts.

The source of truth for machine fields, Worker lifecycle, and Sequence JSON is the applicable contract, not a translated guide. CLI `--help` documents command arguments; `serial-tool user-guide [--lang en|zh-TW]` opens the bundled bilingual CLI guide in the default browser without internet access. Desktop provides its own bilingual offline Help window.

## Contributing

Start with the [Contributing Guide](docs/CONTRIBUTING.md). Keep changes focused and review [AGENTS.md](AGENTS.md), [Testing Guidelines](docs/testing-guidelines.md), and the applicable [machine contracts](docs/contracts/) before opening a pull request. Do not claim simulation, CI, or packaging checks as live-device verification.

## License and disclaimer

Copyright (c) 2026 tom758258. Serial Tool is licensed under the [MIT License](LICENSE). Third-party notices and the separately licensed `serialport` library are described in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt); its MPL-2.0 license text is included at [licenses/MPL-2.0.txt](licenses/MPL-2.0.txt).

The Serial Tool application icon was generated with OpenAI image generation in ChatGPT, then reviewed and selected by the project maintainer.

Serial Tool is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by hardware, operating system, or framework vendors. Third-party names, products, and trademarks belong to their respective owners. Users must comply with applicable third-party software, driver, hardware, and documentation licenses. No warranty is provided under the MIT License.
