# Serial Tool CLI User Guide

This guide explains everyday use of the installed `serial-tool` CLI. The CLI README includes detailed options; `serial-tool <command> --help` lists currently accepted flags. Open the bundled offline guide with `serial-tool user-guide` (English) or `serial-tool user-guide --lang zh-TW` (Traditional Chinese).

## Choose Your Interface

The Windows release includes two operator-facing executables. Choose the interface for your workflow.

| Program | Use |
| --- | --- |
| `serial-tool.exe` | CLI commands, scripts, and automation. |
| `Serial Tool.exe` | Desktop application for interactive COM/TCP communication. |

This guide covers the CLI. For the graphical interface, open `Serial Tool.exe` from the same release folder, then select `Help` in the upper-right corner to open the bundled offline Desktop guide.

## 1. Start and inspect the CLI

For the Windows release, open PowerShell in the folder containing `serial-tool.exe` and run:

```powershell
.\serial-tool.exe --help
.\serial-tool.exe --version
.\serial-tool.exe list-ports
.\serial-tool.exe manifest --json
```

If `serial-tool` is already on `PATH`, use the unprefixed `serial-tool` commands shown below. For development, run `cargo run -p serial-tool-cli -- <command>` from the repository root.

`list-ports` enumerates local COM ports without opening them. `manifest --json` describes machine integration; it is not a device probe.

## 2. Choose COM or TCP

UART is the default transport. Select a real port and baud rate for Live operations:

```sh
serial-tool send --port COM4 --baud 115200 --text "STATUS?"
```

TCP is a raw **client** transport. Use host/IP and a device port, not an HTTP URL:

```sh
serial-tool send --transport tcp --host 127.0.0.1 --tcp-port 5025 --hex "AA 55"
```

| Transport | Default settings |
| --- | --- |
| UART | 8 data bits, no parity, 1 stop bit, no flow control, 1000 ms timeout |
| TCP | 3000 ms connect timeout, 1000 ms shared I/O timeout |

Do not mix UART-only and TCP-only options. The UART timeout (`--timeout-ms`) may be `0`, with the resulting behavior left to the driver; TCP connect and I/O timeouts must be positive. TCP does not frame messages or reconnect automatically.

## 3. Send, receive, query and dry-run

```sh
serial-tool send --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A"
serial-tool send --port COM4 --baud 115200 --file payload.bin
serial-tool receive --port COM4 --baud 115200 --max-bytes 256
serial-tool query --port COM4 --baud 115200 --text "STATUS?" --until-text "OK" --max-bytes 1024
serial-tool send --port COM4 --baud 115200 --hex "AA 55" --dry-run --json
```

- **Inputs:** `send` accepts exactly one of `--text`, `--hex`, `--file`; `query` accepts one Text/Hex payload and one Text/Hex delimiter, but not a file.
- **Text and hex:** Text sends exact UTF-8 without an automatic CR/LF. Hex supports explicit non-text bytes.
- **Raw file:** Raw file transmission does not transform its contents.
- **Machine-output file echo:** With `send --file` and machine output (`--json` or `--format json|jsonl`), `tx_hex` contains the entire file as hex (two characters per byte). Avoid large or sensitive files in this form, or use Worker `send-file`, which does not echo the payload.
- **Dry-run:** Dry-run validates without opening physical or TCP resources.

For `receive`, `query`, and `sequence run`, `--rx-display hex|text|both` affects only human-readable presentation; JSON/JSONL retains canonical raw-byte fields. See the CLI machine contract for format and exit-code details.

## 4. Interactive Terminal

```sh
serial-tool terminal --mode live --port COM4 --baud 115200
serial-tool terminal --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
```

- **Connection:** Terminal keeps one connection and continuously receives while accepting typed TX.
- **Input and display:** Enter submits an input line; `--tx-format text|hex` and `--line-ending none|lf|crlf` control input, while `--rx-display hex|text|both|stream|hex-stream` (default `hex`) and `--tx-display hex|off` (default `hex`) control display.
- **Exit:** Exit with Ctrl+C or EOF.

For an RX-only display redirected to a file:

```sh
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display stream --tx-display off > rx.txt
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display hex-stream --tx-display off > rx.hex
```

`stream` writes RX text; `hex-stream` joins RX as spaced uppercase hex. Lifecycle/errors use stderr. These are presentation streams, **not** a raw-binary capture protocol or machine JSONL interface.

## 5. Periodic Auto TX

```sh
serial-tool auto-tx --mode live --port COM4 --baud 115200 --hex "AA 55" --interval-ms 500
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --file payload.bin --interval-ms 1000
```

- **Payload and interval:** Specify one nonempty Text/Hex/File payload and a positive interval in milliseconds.
- **Timing:** The first send is immediate; the next interval starts after the previous send completes.
- **File snapshot:** File content is read once before connection.
- **Stop and limits:** Continuous RX runs until Ctrl+C. `auto-tx` has no dry-run or JSON/JSONL mode.

## 6. Sequence files

A Sequence is a JSON file with `sequence_version: 1`, `transport.type/settings`, and ordered steps (`send_text`, `send_bytes`, `send_file`, `wait`, `read`, `read_until`, `repeat`). For example, create `sequence.json`:

```json
{
  "sequence_version": 1,
  "transport": {
    "type": "serial",
    "settings": { "baud_rate": 115200, "data_bits": 8, "parity": "none", "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000 }
  },
  "steps": [
    { "id": "send-1", "type": "send_bytes", "hex": "aa550d0a" },
    { "id": "read-1", "type": "read_until", "delimiter_hex": "0d0a", "max_bytes": 64 }
  ]
}
```

```sh
serial-tool sequence validate --file sequence.json
serial-tool sequence run --file sequence.json --mode live --port COM4
serial-tool sequence run --file sequence.json --mode simulate --simulation-profile-id loopback-v1 --json
```

A TCP Sequence uses `"transport":{"type":"tcp","settings":{"io_timeout_ms":1000}}` and is run with `--transport tcp --host HOST --tcp-port PORT`. Its `--connect-timeout-ms` CLI option defaults to 3000 ms and must be positive (simulate mode also accepts it and requires a positive value, even though no connection is opened); it is distinct from the file's `io_timeout_ms`, and serial Sequence runs forbid `--connect-timeout-ms`. Neither format stores the device resource or execution mode. Validation does not open a connection. See the Sequence Contract.

- **Path and order:** A send_file step references an absolute local-disk path on the executing machine (on Windows, UNC/network-share paths are not accepted). Multiple file steps may be interleaved with Wait, Read and Repeat.
- **Execution and validation:** At execution time each file is read and transmitted as unmodified raw bytes in chunks of up to 4096 bytes each; validation checks path syntax but does not open the file.
- **Results:** Results contain the file name, initial file size and confirmed written byte count, not the full file bytes or a TX Transcript entry.
- **Worker:** Ordinary Worker run-sequence resolves the absolute local-disk path (on Windows, UNC/network-share paths are not accepted) on the Worker host, without uploading the file.

## 7. Worker and streaming

For a persistent machine-controlled process:

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id loopback-v1 --control-port 0
```

The Worker exposes localhost-only HTTP control and JSONL events. Ordinary Workers accept `send`, `send-file`, `receive`, `query`, and `run-sequence` (one active job). To receive autonomous simulation bytes, explicitly enable streaming:

```sh
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

`periodic-rx-v1` is **only for Streaming Simulation Workers** and does not echo TX. Streaming Workers accept only `send` and `send-file`; RX events carry raw bytes, not guaranteed packet boundaries. HTTP acceptance is not job completion; Worker Stop acceptance is not process exit. `/stop` does not interrupt an ordinary job already in progress (except that `send-file` stops cooperatively between chunks), so with a long timeout, shutdown waits for the active job to finish. See the Worker Contract.

### Ordinary Worker RX completion

`receive_mode` is optional. `query` sends TX before RX and does not support `single`.

These are Worker capabilities for Orchestrator, not additional standalone CLI, Desktop, or Sequence modes.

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

See the Serial Worker Contract for exact JSON arguments and outcomes.

## 8. Common problems and limits

- **Nothing receives:** verify COM port or TCP destination, baud/line settings, and the device's actual response format. An empty read timeout does not always mean disconnection.
- **Unexpected text:** use Hex; raw device bytes are authoritative, and display may replace invalid UTF-8.
- **Incorrect line ending:** `send --text` does not append CR/LF; use explicit Hex or interactive Terminal's line-ending option.
- **Transport argument error:** do not pass `--port`/`--baud` to TCP, or `--host`/`--tcp-port` to UART.
- **No hardware available:** use supported `loopback-v1` simulation in Terminal, Auto TX, Sequence Run, or Worker; one-shot dry-run validates instead of simulating I/O.
- **Cannot run a Sequence:** confirm its transport/settings match the runtime selection. The legacy root `serial` JSON layout is not accepted.
- **Worker streaming command rejected:** `receive`, `query`, and `run-sequence` are only available without `--streaming`.

Serial Tool does not automatically retry failed sends, decode device protocols, or provide a capture database. For technical settings and complete command cases, see the CLI README.
