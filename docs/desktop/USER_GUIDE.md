# Serial Tool Desktop User Guide

This guide describes the existing Windows-first Desktop controls for operators of COM or raw TCP devices.

## Choose Your Interface

The Windows release includes two operator-facing executables. Choose the interface for your workflow.

| Program | Use |
| --- | --- |
| `serial-tool.exe` | CLI commands, scripts, and automation. |
| `Serial Tool.exe` | Desktop application for interactive COM/TCP communication. |

This guide covers Desktop. For command-line instructions, open PowerShell in the release folder and run `.\serial-tool.exe user-guide --lang en` to open the bundled offline CLI guide.

## Getting started

On Windows, install the system Microsoft Edge WebView2 Runtime. If it is missing, the application offers to open the official download page and exits without creating a Tauri window; it does not install WebView2. Start `Serial Tool.exe` from the Windows release folder.

The main areas are **Connection Setup**, **Terminal**, and **Sequence**. Choose COM or TCP and Live or Simulation before connecting. Desktop Simulation uses only `loopback-v1`; `periodic-rx-v1` is for Streaming Simulation Workers and is not a Desktop mode.

## Language and Appearance

- **Language:** The top-right Language control switches between English and Traditional Chinese without reloading. The displayed name is the current language.
- **Preference:** The selected language is remembered locally (`serial-tool.locale`); the first launch uses the WebView language preference, with English as fallback.
- **Appearance:** Language and Appearance are independent. Each click of the Appearance control cycles System → Light → Dark → System. The selected appearance is remembered locally (`serial-tool.theme`); with no saved preference, it starts as System.
- **Unchanged data:** Switching language never changes device connectivity, terminal bytes, Sequence data, or exported file formats. Core/CLI/Worker diagnostics and machine-readable data are not translated.

## Offline Help

- **Open:** Select **Help** at the top right to open the built-in offline guide in a separate window.
- **Settings:** Its language and appearance (System, Light, or Dark) follow the current Desktop settings; Help has no separate language selector.
- **Refresh:** After changing the language or appearance in the main window, select **Help** again to update the existing window. If nothing changed, Help is focused without reloading the current chapter.
- **Offline:** The guide works offline without requiring GitHub or other online resources.

## Connection Setup: COM and TCP

In Connection Setup, choose COM Port or TCP/IP using the transport tabs.

| Transport (Live) | Settings and controls |
| --- | --- |
| COM Port | Select an explicit physical port; Refresh ports lists available ports and USB metadata without opening them. Set baud rate, data bits, parity, stop bits, flow control and timeout. |
| TCP/IP | Enter a hostname, IPv4 or IPv6 address, device Port (1–65535), Connect Timeout (default 3000 ms) and shared read/write I/O Timeout (default 1000 ms). |

- Host and Port are separate fields; do not enter an HTTP URL.
- TCP is a raw byte-stream client: it does not provide HTTP, frames, auto-reconnect, or a guarantee that DNS plus all address attempts complete within a single Connect Timeout.

- **Mode:** The Connection options gear controls one shared Live/Simulation mode for both transports. Live is the default mode on launch.
- **Simulation:** Simulation uses deterministic `loopback-v1`, with no COM access, DNS lookup, or TCP socket; COM Port selection and TCP Host/Port are disabled but retain their values. TCP timeouts must remain valid in Simulation. Transmitted bytes loop back and are received as RX; Simulation generates no periodic RX of its own.
- **Form values:** The COM and TCP form values are separately retained when switching tabs, but neither is saved across app restarts.
- **Validation:** COM Baud rate must be a positive integer up to 4,294,967,295 and COM Timeout (ms) a nonnegative integer (0 is allowed) that can be represented exactly; blank or invalid values show a message and disable Connect, and are not silently replaced. Other numeric connection settings are validated on Connect.
- **Closing:** Closing the main window disconnects the session (including stopping Auto TX), closes Help, and exits, even if Help is open. Closing Help alone does not affect the connection.

- **Locked controls:** Transport, connection settings and execution mode are locked while connecting, connected, running or disconnecting. Disconnect is available only while connected: while connecting or running a Sequence, wait for the operation to finish; while connected, disconnect first; while disconnecting, wait for it to complete; if already disconnected, switch directly.
- **Connection options:** The gear remains available to view the options; it closes on a second click, outside click or Escape (which restores focus). Hiding options does not reset the mode.
- **Status and RX:** The header shows COM Port or TCP/IP, mode, and the existing connection status. Incoming bytes are automatically received for either transport while connected.

## Terminal transmission and Auto TX

| Manual TX control | Behavior |
| --- | --- |
| Send Text | Transmits the exact UTF-8 bytes entered without adding CR or LF. |
| Send Hex | Accepts ASCII whitespace and case-insensitive pairs of hex digits. |

### Auto TX

| Source | Requirement |
| --- | --- |
| Input (default) | Nonempty Text/Hex payload, shared with Manual Send. |
| File (Raw) | A selected file. |

Switching sources never clears the Send payload; the sources are never combined.

- **Start and timing:** Start Auto TX sends the selected payload immediately, then repeats at the specified positive integer interval in milliseconds until Stop Auto TX or Disconnect. Each interval starts after the preceding send completes; delayed sends are not replayed in a burst.
- **During Auto TX:** Continuous RX remains active. Payload source, payload, format, Auto TX file, and interval are locked.
- **Unavailable:** Manual Send, Send File, and Run Sequence are disabled until Auto TX stops. Core keeps other TX requests Busy while it runs.
- **Still available:** Disconnect, Display Mode, and Clear View.
- **Connection errors:** Stop Auto TX automatically.

### Auto TX file source

- **File selection:** Auto TX Source File (Raw) selects any file without restricting its extension and records only its path.
- **Snapshot:** Start Auto TX then reads the whole file once in the Rust backend and transmits that fixed byte snapshot, so the bytes are the same as Send File (Raw): no UTF-8 conversion, newline conversion, or hex-text parsing.
- **Invalid files:** Empty files, missing files, and unreadable files are rejected with an error and do not start Auto TX or reserve the connection.
- **Restart:** Editing the file while Auto TX runs has no effect; Stop and Start reads it again.
- **Stop and limits:** Stop does not interrupt a send that is already in progress. There is no chunking, progress display, playlist, per-cycle re-read, file-change monitoring, or mid-file cancellation.

## Send File (Raw)

- **Payload:** Send File (Raw) reads a selected file in the Rust backend and transmits its exact bytes.
- **Validation and exact bytes:** Empty files are rejected. There is no UTF-8 conversion, newline conversion, or hex-text parsing: a file containing `AA 55` sends `41 41 20 35 35`.
- **Execution and limits:** File TX excludes other TX and Sequence operations until it finishes. Send File reads the complete file into memory and has no progress, cancellation, chunk delay, XMODEM, or YMODEM support.

## Terminal display modes

- **History:** The terminal keeps up to 5000 TX/RX entries in memory.
- **Modes:** Display Mode offers Events (Hex, lossy UTF-8 Text with escaped controls, or Both) and Continuous RX (Text or Hex).
- **Switching:** Switching modes only rerenders stored raw bytes; it never sends data, reconnects, changes the Send Text/Hex format, or changes the Auto TX payload.
- **Events:** Events keep separate TX/RX rows; TX rows use their existing Hex format.
- **Clear View:** Clear View only clears the on-screen history. It does not clear device buffers or affect the connection.

### Continuous RX

- **Text:** Continuous RX Text retains the former Stream presentation: RX-only content without direction badges or event rows. RX fragments concatenate without event-boundary line breaks; LF creates a newline and CR is omitted. Other control characters remain escaped, and the streaming UTF-8 decoder handles characters split across RX events. This is not an ANSI/VT100 terminal emulator.
- **Hex:** Continuous RX Hex joins received bytes across event boundaries as two-digit uppercase hex pairs with exactly one space between bytes; empty RX events add no separator. CR, LF, NUL, and non-text bytes are displayed literally as hex.
- **Both continuous modes:** Neither Continuous RX mode includes TX events, event labels, or timestamps.

### Show TX

- **Events:** Show TX defaults to On. Turning it Off hides TX rows in Events modes without affecting Send or stored history.
- **Continuous RX:** The control is disabled in both Continuous RX modes without resetting its preference; the preference applies again upon returning to an Events mode.
- **Sequence Result:** Sequence Result continues to offer only Hex, Text, and Both.

## Terminal export

Export writes a snapshot of the current Terminal history in one of three formats.

| Format | Export content |
| --- | --- |
| Terminal Log (Hex) | Human-readable uppercase hex transcript, one entry per line, for example `TX 00 FF` followed by `RX 00 FF`. |
| RX Raw (.bin) | Only received bytes. |
| TX + RX Raw (.bin) | Every TX and RX entry's bytes in history order. |

Raw exports contain no direction labels, separators, line endings, event boundaries, timestamps, or other metadata. Their default filenames include the local export time as `YYYYMMDD_HHmmss`.

- **Menu:** The Export menu closes on a second click, an outside click, Escape (which restores focus to Export), selecting an item, switching views, or Clear View.
- **Display independence:** Display Mode and Show TX only affect presentation and do not filter exports.
- **Availability:** RX Raw is unavailable until at least one RX byte exists.
- **History limits:** Clear View clears the current Terminal history, so cleared data is no longer available for any export. Entries evicted by the 5000-entry history limit are likewise unavailable. Starting a new connection also clears the Terminal history, so export anything you still need before reconnecting; if the connection attempt fails, the previous history is restored.
- **Capture and replay:** Export is a manual snapshot, not a continuous capture writer. TX + RX Raw is a flattened byte history and is not a protocol/session replay format; bytes that originally came from the device are transmitted as TX if that file is later sent with Send File (Raw).

## Sequence

### Supported steps and editing

| Step | Purpose |
| --- | --- |
| Send Text | Send text as UTF-8 bytes. |
| Send Bytes | Send raw bytes. |
| Send File (Raw) | Send a local file as raw bytes. |
| Wait | Wait for the configured duration. |
| Read | Perform a bounded read. |
| Read Until | Read through a configured delimiter. |
| Repeat | Repeat child steps; nested repeats are supported. |

Properties shows a short explanation for the selected step. Drafts may be temporarily invalid while editing. Validate, Save and Run use Core's unified Sequence v1 parser and validation.

| Editor control | Behavior |
| --- | --- |
| New | Create an empty UART or TCP draft according to the selected transport tab. |
| Load | Keep the JSON's own transport, even if it differs from the current tab. |
| Save / Validate | Save or validate the draft without requiring a connection. |
| Add Step / Add Child | Add a step or a child step. |
| Delete / Move Up / Move Down | Delete or reorder steps. |
| Copy from Connection Setup | Available only when the editor transport matches the Connection Setup tab; copies only the applicable settings (six UART line parameters or TCP I/O Timeout). |

Changing transport tabs or copying settings neither changes the connection nor automatically converts a loaded Sequence. While a Sequence is running, the editor is locked: its steps, settings, and New/Load/Save/Validate/Run controls cannot be changed until the run finishes.

### Transport settings and Run requirements

Sequence files use `transport: {type, settings}`, not the legacy root `serial`.

| Item | UART | TCP |
| --- | --- | --- |
| Sequence settings | Original six line parameters | Only `io_timeout_ms`; never Host, Port or Connect Timeout |
| Device resource and execution mode | Selected in Connection Setup | Selected in Connection Setup |

- The editor shows Not connected, Settings match, or an explicit transport or settings mismatch.
- Run requires an active session of the same transport and matching settings: all six UART settings or the single TCP I/O Timeout.
- A mismatch disables Run and leaves the connection and draft intact.
- Core rechecks the match before executing the shared StepRunner and producing the existing result/transcript.

### Results and Save Result

| Item | Behavior |
| --- | --- |
| Last result | Held only in application memory, including completed steps, raw-byte transcript and failure partial bytes when available. Starting a new Run clears the previous result. |
| Step Results and Transcript | Scrollable area below the visible status and controls. Bytes received by Read and Read Until steps are recorded as RX entries in the Transcript. Each new run starts at the top; switching RX display does not reset the scroll position. |
| Failed runs | Retain the failing step, error, completed results, transcript and partial bytes when available. |
| Save Result | Exports the complete result as JSON with original byte arrays, regardless of RX display. Disabled until a result exists. It does not include a Send File step's file payload itself; that step records only the file name, initial size, and confirmed written byte count. |

There is no saved run history or automatic result directory.

### Send File (Raw) in a Sequence

1. Add one Send File (Raw) step for each local file.
2. Use the file picker or enter an absolute path on a local disk (on Windows, UNC/network-share paths are not accepted).
3. Arrange the steps with Wait, Read, or Repeat as needed.

- The executing machine must have access to each path. The file is read and sent as raw bytes when that step runs.
- A missing, empty, or unreadable file fails the step.
- Results show the file name, initial size, and confirmed written byte count; the file payload itself is not stored in the Sequence Transcript or in Save Result.

## Troubleshooting and current limits

- **Cannot switch transport or edit settings:** Connection/mode controls are locked while connecting, connected, running or disconnecting, and Disconnect is available only while connected. While connecting or running a Sequence, wait for the operation to finish; while connected, disconnect first and wait for it to complete; while disconnecting, wait; if already disconnected, switch directly.
- **Unexpected text:** Inspect Hex. Raw bytes, not the display decoder, are authoritative.
- **No response after Text TX:** Confirm whether the device needs CR/LF; Text TX does not add either automatically.
- **TCP does not connect:** Check Host/IP and device Port, not an HTTP URL. TCP is a raw client without automatic reconnect.
- **Sequence Run is disabled:** Validate the JSON and match its transport and settings to the active session.
- **Export unavailable:** Exports use current in-memory Terminal history. Clear View, the 5000-event cap, and starting a new connection discard data from the export snapshot, so export before reconnecting if you need the old history; a failed connection attempt restores the previous history.
- **Send File or Sequence disabled during Auto TX:** Stop Auto TX first.

There is no persistent run-history database, continuous disk capture, or protocol framing in this version.
