# Contributing to Serial Tool

Contributions are welcome: issue reports, focused fixes, documentation, tests, and communication or simulation improvements. Keep pull requests focused on a concrete requirement and explain any change to a public interface, device I/O, or execution boundary. Avoid unrelated refactoring.

## Development Setup

Work from the repository root. See the [root README](../README.md) and component guides for current prerequisites and commands.

| Component | Setup |
| --- | --- |
| Core and CLI / Worker | Rust toolchain supporting edition 2024; the root Cargo workspace and tracked `Cargo.lock`. |
| Desktop | Rust 1.94 or newer (required by the locked Desktop dependencies, currently Tauri 2.13), Node.js/npm, Tauri 2 platform prerequisites, and the system WebView2 Runtime on Windows. Desktop has a separate Rust workspace and lockfile. |
| Offline Help development | Python and the pinned dependency in [requirements-help.txt](../scripts/requirements-help.txt); not required for normal EXE builds. |

For example, from the repository root:

~~~powershell
cargo build --workspace --locked
cd apps/desktop
npm ci
npm run tauri -- dev
~~~

See the [Desktop README](desktop/README.md) for additional frontend and Tauri commands. Keep the existing workspace and dependency boundaries; ordinary changes do not require release packaging.

## Architecture and Ownership

| Component | Responsibility |
| --- | --- |
| `crates/serial-tool-core` | UART/COM and raw TCP client transports, settings, persistent session runtime, simulation, and Sequence execution. |
| `crates/serial-tool-cli` | Human CLI and machine-readable Worker adapters over Core. |
| `apps/desktop` | Tauri 2 and React/TypeScript presentation, using Core directly rather than CLI or Worker. |

- Core owns reusable communication and execution behavior; adapters must not create separate transport engines.
- One connected session has one I/O owner. Continuous RX and StepRunner must not compete for a read.
- Keep orchestration in the orchestrator project. Serial Tool does not provide a device-transport TCP server mode (the Worker's local HTTP control plane is separate), device-specific protocol decoding, automatic reconnect, or persistent run history.

See [Monorepo Layout](architecture/monorepo-layout.md) and [AGENTS.md](../AGENTS.md) for durable repository boundaries.

## Testing Expectations

Follow [Testing Guidelines](testing-guidelines.md) and the relevant baseline in [AGENTS.md](../AGENTS.md). Start with the narrowest relevant checks, then run applicable workspace checks when practical.

- Default validation is hardware-free; use deterministic simulation or local sockets as appropriate.
- Protect public contracts, meaningful behavior and component boundaries, rather than incidental prose or implementation details.
- Report tested commit/platform and distinguish PASS, FAIL, SKIPPED, BLOCKED and NOT RUN.
- For documentation-only changes, check links, commands, technical semantics and affected Help bundles; do not add a new test matrix or run release acceptance just to verify Markdown.

For example, for a Core change, from the repository root:

~~~powershell
cargo test -p serial-tool-core --locked
git diff --check
~~~

Select more focused tests when available. The existing CI covers Rust and Desktop on Linux and Windows. Formal Windows release acceptance uses [release-acceptance.ps1](../scripts/release-acceptance.ps1) from clean committed HEAD, only for release candidates or relevant packaging/distribution validation; see the [root README](../README.md). It is hardware-free and does not create a tag or Release.

## Real-Hardware Validation

Real COM or remote TCP validation is separate from CI, simulation and release acceptance. Perform it only when the changed behavior warrants it and with explicit operator authorization.

- Use the operator-supplied device resource, transport settings and intended operation. Do not guess settings, transmit unknown bytes or scan device endpoints without approval.
- Dry-run must not open a COM port, TCP socket or resolve DNS. Simulation must not masquerade as Live execution.
- Describe the tested resource type, commit, operation, outcome and exclusions without publishing private endpoints, device identifiers, sensitive payloads or raw private artifacts.
- Do not treat a no-hardware result or successful packaging as evidence of live-device or GUI behavior.

## Public Contracts

Read the applicable [contracts](contracts/) before changing CLI, Worker or Sequence behavior:

- [Serial CLI JSON/JSONL Contract](contracts/serial-cli-jsonl-contract.md)
- [Serial Worker Contract](contracts/serial-worker-contract.md)
- [Serial Sequence Contract](contracts/serial-sequence-contract.md)
- [Serial Orchestrator Workflow Contract](contracts/serial-orchestrator-workflows.md)

The shared Common contracts are in the same [contracts directory](contracts/).

Preserve canonical machine fields, structured output, validation, lifecycle, error and result semantics, and shared Common compatibility. Obtain explicit approval for changes to public CLI/Worker behavior, shared contracts, component ownership, persistence or distribution strategy as required by [AGENTS.md](../AGENTS.md). Do not bump a schema merely to record an internal implementation change.

## Desktop and Localization

Keep Tauri commands thin and Core authoritative. Follow the existing English and Traditional Chinese UI and documentation conventions.

- Preserve device/session state, raw bytes and machine-facing fields when changing presentation.
- Keep locale and appearance independent; do not translate machine-readable data or raw Core diagnostics.
- Use the [Desktop README](desktop/README.md) for ownership and setup; use the [Desktop User Guide](desktop/USER_GUIDE.md) for operator workflows.

## Documentation

| Document | Purpose |
| --- | --- |
| Root and component README files | Project entry points, setup and engineering references. |
| USER_GUIDE files | Operator tasks, controls, limits and troubleshooting. |
| CONTRIBUTING.md | Human contribution workflow and links to maintained rules. |
| AGENTS.md, testing guidelines and contracts | Durable development boundaries, validation expectations and authoritative machine semantics. |
| [Architecture](architecture/monorepo-layout.md) | Repository layout, workspaces and documentation ownership. |
| [Offline Help maintenance](help/README.md) | Help sources, generation, synchronization and link policy. |
| [Changelog](../CHANGELOG.md) | Released-version changes and known limitations. |

Keep existing English and Traditional Chinese document pairs semantically aligned. Prefer concise introductions, tables for controls and settings, lists for limits, and numbered steps for workflows. Preserve technical details, command examples and links.

Follow [Offline Help maintenance](help/README.md) when changing any CLI or Desktop `USER_GUIDE`, `docs/help/template.html`, or `docs/help/help.css`. Regenerate and check the Help bundles using the maintained generator in the same change; never edit generated Help directly.

~~~powershell
python scripts/generate_help.py
python -B scripts/test_generate_help.py
python scripts/generate_help.py --check
~~~

Keep tracked documentation durable and free of temporary plans, run-specific evidence and private context.

## Pull Request Checklist

- [ ] The change is focused, with architecture, communication and public contract boundaries preserved.
- [ ] Relevant no-hardware checks and whitespace checks have been run.
- [ ] Failed, skipped, blocked and unrun checks are reported.
- [ ] Documentation links, bilingual pairs and affected generated Help are aligned.
- [ ] Any applicable live validation is authorized, bounded and documented without private data.
- [ ] No unnecessary dependency, unrelated change or runtime evidence is included.
