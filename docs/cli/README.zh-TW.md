# Serial Tool CLI / Worker

本 README 提供工程命令參考、自動化及開發資訊。日常操作請見 [CLI 使用指南](USER_GUIDE.zh-TW.md)；機器欄位及生命週期以正式合約為準。

## 快速導覽

- [文件集](#文件集)
- [用途與目前支援範圍](#用途與目前支援範圍)
- [套件內容與整合](#套件內容與整合)
- [環境需求](#環境需求)
- [安裝與呼叫方式](#安裝與呼叫方式)
- [開發與建置](#開發與建置)
- [快速開始](#快速開始)
- [通訊設定](#通訊設定)
- [執行模式](#執行模式)
- [指令參考](#指令參考)
- [互動式終端](#互動式終端)
- [自動傳送](#自動傳送)
- [序列操作](#序列操作)
- [Worker 整合](#worker-整合)
- [Worker 持續接收](#worker-持續接收)
- [調度器整合](#調度器整合)
- [輸出格式](#輸出格式)
- [結束代碼與錯誤](#結束代碼與錯誤)
- [使用範例](#使用範例)
- [停止與資源清理](#停止與資源清理)
- [測試與驗證](#測試與驗證)
- [安全與限制](#安全與限制)
- [疑難排解](#疑難排解)

## 文件集

- [CLI 使用指南](USER_GUIDE.zh-TW.md) — 日常操作。
- [專案 README](../../README.zh-TW.md) — 概覽及建置。
- [Core README](../core/README.zh-TW.md) — Transport 與權責。
- [Desktop README](../desktop/README.zh-TW.md) — 原生介面及整合。
- [Serial CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md)
- [Serial Worker Contract](../contracts/serial-worker-contract.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Serial Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md)
- [Common Worker Protocol](../contracts/common-worker-protocol.md)
- [Common Streaming Extension](../contracts/common-streaming-extension.md)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [AGENTS.md](../../AGENTS.md)、[Testing Guidelines](../testing-guidelines.md)

## 用途與目前支援範圍

CLI 用於工程診斷、本機自動化及持續非互動 Worker 整合。支援 UART／COM 及 Raw TCP Client，不提供 Server、Framing、TLS、重新連線或任意設備協定。單次結果與 Worker 各有不同合約。

## 套件內容與整合

| `crates/serial-tool-cli/` 下路徑 | 權責 |
| --- | --- |
| `src/main.rs`、`src/lib.rs` | 執行入口、Clap 解析、單次命令與輸出映射 |
| `src/terminal.rs`、`src/auto_tx.rs` | 人工操作的持續 Runtime Adapter |
| `src/sequence.rs`、`src/sequence_result.rs` | Sequence Validate／Run 及結果映射 |
| `src/worker.rs` | 持續 HTTP／JSONL Worker、Job 受理與生命週期 |
| `src/help.rs`、`help/` | 內建離線指南 |

`serial-tool-cli` 是 Cargo 成員；`serial-tool` 為其執行檔。Transport 及 Sequence 行為歸 `serial-tool-core`；Desktop 直接使用 Core。

## 環境需求

- Windows 發行版：解壓完整套件，直接執行 `serial-tool.exe`，不需 Cargo。
- 原始碼建置：安裝符合 Edition 2024 及鎖定相依的 Rust 工具鏈；僅建 CLI 不需 Tauri 或 npm。
- Live UART 須可存取 OS 裝置／Driver；Live TCP 須可連線的 Client Endpoint。Simulation 與 Dry-run 不需實機。
- 離線 Help 使用預設瀏覽器，不須網路。

## 安裝與呼叫方式

使用 Windows 發行目錄，或從 Repository 根目錄建置。範例使用 PATH 上的 `serial-tool`；PowerShell 在解壓目錄內用 `.\serial-tool.exe`，或於 Repository 根目錄使用 `cargo run -p serial-tool-cli --locked -- <command>`；僅 `--` 後為執行檔參數。

## 開發與建置

在 Repository 根目錄執行：

```sh
cargo build -p serial-tool-cli --locked
cargo build -p serial-tool-cli --release --locked
cargo test -p serial-tool-cli --locked
cargo run -p serial-tool-cli --locked -- --help
```

Root Workspace 建置 Core 與 CLI，不含 Tauri。Release CLI 位於 `target/release/`（Windows 為 `serial-tool.exe`）。Repository 的 `scripts/build-all.ps1` 建置及複製兩個 Windows EXE 供發行套件使用；CLI-only 文件驗證不需要它。

## 快速開始

在指定實機資源前先查閱介面。下列範例不建立連線或執行設備 I/O（探索僅列出 OS 埠）。

```sh
serial-tool --help
serial-tool manifest --json
serial-tool list-ports
serial-tool send --port COM4 --baud 115200 --text "STATUS?" --dry-run --json
serial-tool query --transport tcp --host 127.0.0.1 --tcp-port 5025 --text "STATUS?" --until-text "OK" --dry-run --json
```

僅在另行授權的設備操作時替換範例 Live 位址。

## 通訊設定

| 參數 | 適用 | 用途與限制 |
| --- | --- | --- |
| `--transport` | 通用連線 | serial（預設）或 tcp，不可混用專屬選項 |
| `--port` | UART Live | 非空埠名稱，Simulation 禁止 |
| `--baud` | UART | 正 u32，必填；Sequence run 由檔案取得 |
| `--host` | TCP Live | IP 或 Hostname，非 URL；TCP Simulation 禁止 |

其餘參數如下（毫秒除非另有說明）。

| 參數 | 適用 | 可用值、預設與範圍 |
| --- | --- | --- |
| `--data-bits` | UART | `5..=8`；預設 `8` |
| `--parity` | UART | `none\|odd\|even`；預設 `none` |
| `--stop-bits` | UART | `1..=2`；預設 `1` |
| `--flow-control` | UART | `none\|software\|hardware`；預設 `none` |
| `--timeout-ms` | UART | 預設 `1000`；可為 `0`，其逾時語意交由驅動決定 |
| `--tcp-port` | TCP Live | `1..65535` |
| `--connect-timeout-ms` | TCP | 預設 `3000`；須為正 |
| `--io-timeout-ms` | TCP | 預設 `1000`；須為正 |
| `--max-bytes` | `receive`、`query` | 預設 `1024`；範圍 `1..1048576` |
| `--control-port` | Worker | 範圍 `0..65535`；預設 `0` 自動選用可用的本機控制埠 |
| `max_bytes` | Worker `receive`／`query`（非 Fixed） | 預設 `1024`；範圍 `1..1048576` |
| `expected_bytes` | Worker `fixed` 模式 | 必填；範圍 `1..1048576` |
| `idle_gap_ms` | Worker `idle` 模式 | 必填；須為正，至多 `4294967295` |
| `delimiter_hex` | Worker `receive`／`query` 的 `delimiter` 模式 | 必填；`1..=max_bytes` bytes |

UART／TCP 連線旗標適用於接受連線設定的指令；`sequence run` 的 UART 線路設定或 TCP `io_timeout_ms` 來自 Sequence 檔案（TCP `--connect-timeout-ms` 仍為 CLI 選項，見 Sequence 章節）。

- **RX 顯示：** 對 `receive`、`query`、`sequence run` 可使用 `--rx-display hex|text|both`（預設 Hex）；Hex 使用大寫且以空白分隔的位元組，Text 使用 Lossy UTF-8 並跳脫控制字元，Both 顯示兩者。顯示模式不影響 JSON／JSONL 的小寫 Hex 機器輸出。

## 執行模式

| 命令 | UART | TCP | Dry-run | Simulate | Live |
| --- | --- | --- | --- | --- | --- |
| `user-guide`、`manifest`、`list-ports` | 無裝置 I/O | 無裝置 I/O | 不需要 | 否 | 否 |
| `send`、`receive`、`query` | 支援 | 支援 | 支援 | 否 | 支援 |
| `terminal`、`auto-tx` | 支援 | 支援 | 否 | loopback-v1 | 支援 |
| `sequence validate` | 格式驗證 | 格式驗證 | 無 I/O | 無模式 | 否 |
| `sequence run` | 支援 | 支援 | 否 | loopback-v1 | 支援 |
| Ordinary `worker` | 支援 | 支援 | 否 | loopback-v1 | 支援 |
| Streaming `worker` | 支援 | 支援 | 否 | loopback-v1、periodic-rx-v1 | 支援 |

單次操作若未選 `--dry-run` 即執行 Live；持續操作（含 Sequence run）須明確 `--mode live|simulate`。Dry-run 驗證請求及適用的檔案輸入，不開啟埠、連線 Socket 或解析 DNS；Simulation 使用記憶體 Transport 實際執行，不代表 Live 行為已驗證。

## 指令參考

使用 `serial-tool <command> --help`查閱語法（Clap 提供 `-h`／`--help` 及根命令 `-V`／`--version`）。十個產品頂層命令：

| 命令 | 用途 | 專屬參數 |
| --- | --- | --- |
| `user-guide` | 開啟內建離線指南 | `--lang en\|zh-TW`（預設 en） |
| `manifest` | 靜態身分／Worker 能力 | 輸出選項 |
| `list-ports` | 探索序列埠，不開啟 | 輸出選項 |
| `send` | Raw Write + Flush | `--text`、`--hex`、`--file` 擇一；`--dry-run`；連線與輸出 |
| `receive` | 單次有界讀取 | `--max-bytes`、`--rx-display`、`--dry-run`；連線與輸出 |
| `query` | Write/Flush 後讀至分隔符 | `--text`、`--hex` 擇一；`--until-text`、`--until-hex` 擇一；`--max-bytes`、`--rx-display`、`--dry-run`；連線與輸出 |
| `terminal` | 持續互動終端 | 模式/Profile、連線、RX/TX 顯示、TX 格式與行尾 |
| `auto-tx` | 週期固定 Payload | 模式/Profile、連線、Payload 擇一、Interval、RX/TX 顯示 |
| `sequence` | 驗證／執行 Sequence 檔 | 見下列子命令 |
| `worker` | 本機機器介面 | 模式/Profile、連線、Control Port、Streaming |

### 離線指令

```sh
serial-tool user-guide
serial-tool user-guide --lang zh-TW
serial-tool manifest --format jsonl
serial-tool list-ports --json
```

Manifest 為靜態，不探索或開啟設備。探索回傳埠名稱／類型及 USB VID/PID、選用字串。`user-guide` 在預設瀏覽器開啟內建英文或繁體中文 Help，不是機器呼叫介面。

### 單次 Send、Receive 與 Query

| 選項 | 適用 | 限制 |
| --- | --- | --- |
| `--text <TEXT>` | send、query | 非空 UTF-8，精確位元組 |
| `--hex <HEX>` | send、query | 非空且成對 Hex 數字，允許 ASCII 空白 |
| `--file <FILE>` | send | 非空可讀取整份檔案，與 Text/Hex 互斥 |
| `--until-text <TEXT>`、`--until-hex <HEX>` | query | 恰一項非空分隔符，須符合 Max Bytes |
| `--max-bytes <N>` | receive、query | 1–1048576；預設 1024 |
| `--rx-display <MODE>` | receive、query、sequence run | hex（預設）、text 或 both |
| `--format <FORMAT>`、`--json` | 支援機器輸出的單次指令 | text（預設）、json、jsonl；Alias 互斥 |
| `--dry-run` | send、receive、query | 無 I/O 驗證 |

```sh
serial-tool manifest --json
serial-tool list-ports
serial-tool list-ports --json
serial-tool send --port COM4 --baud 115200 --text "STATUS?"
serial-tool send --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A"
serial-tool send --port COM4 --baud 115200 --file payload.bin
serial-tool send --port COM4 --baud 115200 --file payload.bin --dry-run --json
serial-tool receive --port COM4 --baud 115200 --max-bytes 256
serial-tool query --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A" --until-hex "0D 0A" --max-bytes 1024
serial-tool query --port COM4 --baud 115200 --text "STATUS?" --until-text "OK" --max-bytes 1024 --dry-run --json
serial-tool send --transport tcp --host 127.0.0.1 --tcp-port 5025 --hex "AA 55"
serial-tool query --transport tcp --host 127.0.0.1 --tcp-port 5025 --text "STATUS?" --until-text "OK"
```

- **Send：** `send` 必須恰好指定 `--text`、`--hex` 或 `--file` 之一，空 Payload 為輸入錯誤（Exit Code 2）；原始檔不進行文字解碼或換行／Hex 轉換，空檔、遺失或無法讀取檔案會拒絕，檔案輸入錯誤 Exit Code 為 2。檔案輸入使用與 Text／Hex 相同的 TX 機器欄位。
- **機器輸出的檔案回顯：** `send --file` 搭配機器輸出（`--json` 或 `--format json|jsonl`）時，`tx_hex` 會包含整份檔案的 Hex（每 byte 兩字元）；避免以此形式處理大檔或敏感檔，或改用不回顯 Payload 的 Worker `send-file`。
- **Dry-run：** Dry-run 可讀取並驗證檔案，但不開埠、不建立 TCP Socket 或進行 DNS。

- **Query：** `query` 必須從 `--text`／`--hex` 選一項，再從 `--until-text`／`--until-hex` 選一項；不接受 `--file`，空 Payload 或空 Delimiter 為輸入錯誤（Exit Code 2）。
- **Text／Hex：** Text 原樣轉成 UTF-8，不自動加 CR／LF；需控制位元組時應用 Hex。機器可讀的原始位元組一律使用無分隔符號的小寫 Hex。

- **UART：** `--transport` 預設 `serial`。UART 單次指令須有 `--port`、`--baud`；線路設定使用 `--data-bits`、`--parity`、`--stop-bits`、`--flow-control`、`--timeout-ms`（見通訊設定）。
- **TCP：** TCP 需 `--transport tcp`、`--host`、`--tcp-port`，不能混用 UART 專用參數；逾時以 `--connect-timeout-ms`／`--io-timeout-ms` 設定（見通訊設定）。
- **傳輸限制：** TCP Live 支援 IPv4、IPv6、Hostname；Dry-run 不解析 DNS。

- **Receive 與 Dry-run：** `receive` 只執行一次有界讀取；其 Dry-run 不開啟或確認實體埠。
- **輸出：** `--format text|json|jsonl` 預設為 `text`，`--json` 等同 `--format json`；`--json` 與 `--format` 不可並用。

## 互動式終端

持續連線並接收 RX，同時從標準輸入送出文字或 Hex：

```sh
serial-tool terminal --mode live --port COM4 --baud 115200
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
serial-tool terminal --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025
serial-tool terminal --transport tcp --mode simulate --simulation-profile-id loopback-v1
```

- **模式、Profile 與資源：** Live 須指定所選傳輸的資源（Serial 的 `--port` 與 `--baud`，或 TCP 的 `--host` 與 `--tcp-port`），且禁止 `--simulation-profile-id`；Simulate 須使用 `--simulation-profile-id loopback-v1`，Serial 模擬仍須 `--baud` 但不給 `--port`，TCP 模擬禁止 `--host`／`--tcp-port`。
- **選項：** 接受與單次指令相同的傳輸設定，另支援 `--rx-display hex|text|both|stream|hex-stream`（預設 Hex）、`--tx-display hex|off`（預設 Hex）、`--tx-format text|hex`（預設 Text）、`--line-ending none|lf|crlf`（預設 None）。
- **輸入：** Enter 送出一行；只移除標準輸入行尾的 LF 或 CRLF，再按選項加入文字行尾，因此檔尾單獨 CR（無 LF）會保留。Text 格式下，空行搭配 `--line-ending none` 為無效輸入，搭配 `lf`／`crlf` 則只送出該行尾；Hex 不套用文字換行。
- **錯誤與離開：** 錯誤輸入不會自動結束 Terminal；EOF／Ctrl+C 正常中斷連線。EOF 允許短暫約 50 ms 的最後監控時間，但不等待設備回覆。
- **機器介面：** 互動式 Terminal **沒有 JSON／JSONL 輸出合約**；持續的機器控制介面仍由 Worker 提供。

- **Stream：** `stream` 只輸出連續 RX 文字，不加前綴或事件分行（LF 換行、略去 CR、跳脫其他控制字元），即使沒有 LF 也會 Flush；CLI 每筆 RX Event 個別做 Lossy UTF-8 解碼，跨事件的多位元組文字可能出現替代字元。
- **Hex Stream：** `hex-stream` 將所有 RX 位元組以大寫、兩位 Hex 加單一空白連接，不加前綴、尾端空白或換行；每筆 RX Event 都會 Flush。例如 `AA 55` 與 `0D 0A` 接成 `AA 55 0D 0A`。
- **輸出串流：** 兩者把 RX 送到 stdout，生命週期、錯誤與 TX Hex 紀錄送到 stderr。
- **TX 顯示：** `--tx-display off` 只隱藏 TX 呈現，不停止傳送。

```sh
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display stream --tx-display off > rx.txt
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display hex-stream --tx-display off > rx.hex
```

## 自動傳送

`auto-tx` 保持單一連線並持續 RX，週期性傳送指定 payload，按 Ctrl+C 停止：

```sh
serial-tool auto-tx --mode live --port COM4 --baud 115200 --text "STATUS?" --interval-ms 1000
serial-tool auto-tx --mode live --port COM4 --baud 115200 --hex "AA 55" --interval-ms 500
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --file payload.bin --interval-ms 1000
serial-tool auto-tx --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --hex "AA 55" --interval-ms 500
```

- **模式：** Live 需指定設備資源，禁止 `--simulation-profile-id`；Simulation 需明確使用 `loopback-v1`，且不能混用設備資源選項。
- **選項：** 接受 Terminal 的連線設定、`--rx-display` 與 `--tx-display`。
- **Payload：** 從 `--text`、`--hex`、`--file` 擇一，內容不可為空。Text／Hex 遵守與 `send` 相同的原始位元組規則。
- **檔案 Snapshot：** 檔案在連線前讀取一次，執行期間檔案修改不影響當次內容。
- **排程：** `--interval-ms` 為必填正整數，以毫秒為單位；第一次立即傳送，後續間隔從上一筆 Send／Flush 完成後開始，不補發錯過的週期。
- **停止與錯誤：** Ctrl+C 停止週期性 TX 並中斷連線。連線／I/O 失敗會清理連線並使用 Exit Code 3；Auto TX 無互動式標準輸入、Dry-run 或 JSON／JSONL 合約。

## 序列操作

Sequence JSON 使用 `sequence_version: 1` 及 `transport.type/settings`，不接受舊的根欄位 `serial`。UART 包含六項線路設定；TCP 只有 `io_timeout_ms`。兩者都**不保存** COM Port、TCP Host／Port、Connect Timeout 或執行模式。

```json
{
  "sequence_version": 1,
  "transport": {
    "type": "serial",
    "settings": { "baud_rate": 115200, "data_bits": 8, "parity": "none", "stop_bits": 1, "flow_control": "none", "timeout_ms": 1000 }
  },
  "steps": [
    { "id": "send-frame", "type": "send_bytes", "hex": "0055aaff0d0a" },
    { "id": "read-frame", "type": "read_until", "delimiter_hex": "0d0a", "max_bytes": 64 }
  ]
}
```

TCP 則用 `"transport": {"type":"tcp","settings":{"io_timeout_ms":1000}}`。Core、Desktop、CLI 與 Worker 共用同一 Sequence 傳輸格式。TCP Sequence Run 的 `--connect-timeout-ms` 是 CLI 選項（預設 3000 ms、須為正；Simulate 亦接受，即使不開啟連線），與檔案內的 `io_timeout_ms` 不同；Serial Sequence Run 禁用 `--connect-timeout-ms`。驗證不開 COM Port、TCP Socket 或 DNS；執行時另提供實際設備資源與模式。Live 禁止 `--simulation-profile-id` 並須指定所選傳輸的資源（Serial 的 `--port`，或 TCP 的 `--host` 與 `--tcp-port`）；Simulate 須使用 `--simulation-profile-id loopback-v1`，Serial 模擬不給 `--port`（含鮑率的 UART 設定來自 Sequence 檔案，`sequence run` 無 `--baud` 選項），TCP 模擬禁止 `--host`／`--tcp-port`。

- **路徑與執行：** `send_file` 步驟使用執行主機可存取的本機磁碟絕對路徑（Windows 不接受 UNC／網路共用路徑）；執行時讀取檔案，並以每次至多 4096 bytes 分塊傳送未轉換的原始位元組。
- **結果：** 結果回報初始檔案大小與已確認寫入位元組數，不將完整檔案內容寫入 TX Transcript；檔案遺失、為空或無法讀取時，該步驟失敗並停止後續步驟。

```sh
serial-tool sequence validate --file sequence.json
serial-tool sequence run --file sequence.json --mode live --port COM4
serial-tool sequence run --file sequence.json --mode simulate --simulation-profile-id loopback-v1 --json
# For a Sequence file whose transport type is tcp:
serial-tool sequence run --file tcp-sequence.json --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --connect-timeout-ms 3000
serial-tool sequence run --file tcp-sequence.json --transport tcp --mode simulate --simulation-profile-id loopback-v1
```

## Worker 整合

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

- **模式、Profile 與資源：** Live 須指定所選傳輸的資源（Serial 的 `--port` 與 `--baud`，或 TCP 的 `--host` 與 `--tcp-port`），且禁止 `--simulation-profile-id`；Simulate 須使用 `--simulation-profile-id loopback-v1`（Streaming 時可用 `periodic-rx-v1`），Serial 模擬仍須 `--baud` 但不給 `--port`，TCP 模擬禁止 `--host`／`--tcp-port`。
- **協定：** Worker 使用 Common v3.0、`v3-only`；HTTP／Runtime JSONL 的 Schema 為 3，Manifest／一般 CLI JSON 為 2。
- **Manifest：** `manifest --json` 宣告 `multi_job`、`startup`、`common.async_jobs` v1，並可選用 `common.streaming` v1。
- **Job 受理：** 普通 Worker 的五個非同步命令為 `send`、`send-file`、`receive`、`query`、`run-sequence`；同時只有一個 Active Job，不額外排隊、並行或提供通用 Cancel。
- **Streaming：** Streaming Worker 僅接收前兩種 Job。
- **控制與事件：** Worker 以 JSONL 寫入 stdout，HTTP 控制面只綁 `127.0.0.1`；`ready` 提供端點 URL。
- **實機：** Live Worker 只保持一條 COM 或 TCP Client 連線。
- **模擬：** 普通（非 Streaming）模擬的 `loopback-v1` 將寫入位元組保留供後續讀取，不開啟實體硬體；Streaming 模擬則即時以 `rx` Event 回報 Loopback 位元組，不累積供後續讀取。
- **Stop：** `/stop` 關閉 Session，不發送設備特定命令；但不中斷進行中的普通 Job（`send-file` 在分塊間合作停止除外），長逾時下 Shutdown 會等進行中的 Job 結束。

### 普通 Worker 的 RX 完成模式

`receive_mode` 可省略。`query` 先 TX 後 RX，不支援 `single`。

| 模式 | Receive | Query | 必填設定／行為 |
| --- | --- | --- | --- |
| `single` | 預設 | 不支援 | 單次 Read。 |
| `delimiter` | 支援 | 預設 | `delimiter_hex`；讀取至分隔符，RX 包含分隔符。 |
| `fixed` | 支援 | 支援 | `expected_bytes`；必須收滿指定的位元組數才成功，不接受 `max_bytes`。 |
| `idle` | 支援 | 支援 | `idle_gap_ms`；無緩衝位元組時，第一個 Byte 前依傳輸 Read Timeout 等待，之後遇到指定靜默間隔即完成 RX。靜默間隔前達到接收上限則以 ReadLimitExceeded 失敗。 |

- **接收上限：** 非 Fixed 模式的 `max_bytes` 是接收上限，不是目標長度（預設 1024）。
- **成功：** Receive／Query 結果使用 `rx_hex`、`rx_bytes`。
- **失敗：** Read Timeout／ReadLimitExceeded 會讓 Job 失敗。
- **Read Timeout 細節：** 確認為普通 Receive／Query 的 Read Timeout 時，新增 `error.details.reason: "read_timeout"`。
- **Partial RX：** Core 提供的部分 RX 使用 `partial_hex`、`partial_bytes`。既有 `single` Receive 逾時時，Partial 欄位存在且為空（`partial_hex: ""`、`partial_bytes: 0`）。
- **多次讀取失敗：** 多次讀取模式確認發生 Read Timeout 或 ReadLimitExceeded 時，只消費已回報的 Session Partial RX。
- **保留位元組：** 未回報的尾端 Session Bytes 與尚未讀取的 OS／設備 RX 均保留，後續操作可能收到延遲資料。
- **文字欄位：** 可選的 UTF-8 `rx_text`、`partial_rx_text` 由 Orchestrator 衍生，不是 Serial Worker 原生結果。

精確參數與結果請見 [Serial Worker Contract](../contracts/serial-worker-contract.md)。

### 原始檔案 Job

`POST /command` 的 `send-file` 使用 Worker 主機上可存取的**本機磁碟絕對路徑（Windows 不接受 UNC／網路共用路徑）**：

```json
{"schema_version":3,"command":"send-file","arguments":{"path":"C:\\TestData\\payload.bin"},"job_id":"send-file-001"}
```

- **傳送與結果：** Worker 以每次至多 4096 bytes 分塊處理 Raw File，回報 `file_bytes` 與已確認的 `bytes_written`，不輸出整份 Payload Hex。
- **Stop：** `/stop` 不中斷其他進行中的普通 Job，但對 `send-file` 會合作式停止尚未發送的分塊，不撤銷已完成的傳送；長逾時下 Shutdown 會等進行中的普通 Job 結束。
- **Simulation：** 普通（非 Streaming）Simulation 會在記憶體保留 Loopback Bytes 供後續讀取，宜使用小檔案；Streaming Simulation 則以 `rx` Event 回報 Loopback 位元組，不累積。

### Job 完成與關閉

- **Job 受理與完成：** HTTP `202` 只表示 Job 已受理；完成需觀察 `job_finished` 的 `state`（`"succeeded"` 或 `"failed"`）、`ok`、`result` 與 Error，`GET /status` 的 `last_job` 亦提供最後結果。
- **關閉：** `POST /stop` 回傳 `200`／`accepted` 並非 Worker 已結束；它不中斷進行中的普通 Job（`send-file` 分塊間合作停止除外），Shutdown 可能須等該 Job 結束，並應確認 Summary、stdout EOF 與子程序 Exit。

### Sequence Job

`run-sequence` 使用內嵌 Sequence，傳輸類型與設定必須匹配 Worker 啟動值。完整格式請以 [Worker Contract](../contracts/serial-worker-contract.md) 與 [Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md) 為準。

| HTTP Endpoint | 行為 |
| --- | --- |
| `GET /status` | 記憶體狀態檢視，不讀寫設備 |
| `POST /command` | 非同步受理，單一 Active Slot |
| `POST /stop` | 受理關閉，等待既有工作清理 |

| 命令 | Arguments | Result |
| --- | --- | --- |
| `send` | `tx_hex` | `tx_hex`, `tx_bytes` |
| `send-file` | `path` | `file_bytes`, `bytes_written` |
| `receive` | `receive_mode`, mode arguments | `rx_hex`, `rx_bytes` |
| `query` | `tx_hex`, `receive_mode`, mode arguments | `tx_hex`, `tx_bytes`, `rx_hex`, `rx_bytes` |
| `run-sequence` | `sequence` | `sequence_version`, `step_results`, `transcript` |

`POST /command` 頂層僅接受 `schema_version`、`command`、`arguments`、`job_id`；Schema 必須為精確 JSON 整數 3，不能提供 Context。JSONL 生命週期：Ready、非 Terminal 的 Accepted/Started、Terminal `job_finished`、Stop Requested、Error（適用時）、Summary，並等待 stdout EOF 與程序 Exit。Job Result 不等同 Summary。參數與回傳細節以 Worker 合約為準。

## Worker 持續接收

持續運作的 Worker 也支援選用的全雙工 RX Streaming，使用 Common v3 Optional Streaming Extension：

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --streaming
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --streaming
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming
```

- **RX／TX：** 啟用 `--streaming` 時，Worker 在 `run_bound` 階段持續輸出 JSONL `rx` Event（`rx_hex`／`rx_bytes`），並透過非同步 HTTP `send`、`send-file` Job 傳送 TX。
- **命令限制：** 此模式**不提供** `receive`、`query`、`run-sequence`；普通 Worker 仍支援這些命令。
- **模擬：** Streaming 模擬的 `loopback-v1` 會即時以 `rx` Event 迴送 TX，不累積供後續讀取；`periodic-rx-v1` 約每 100 ms 自主產生遞增四位元組 Big-endian 計數，**不迴送 TX 且僅限 Streaming Simulation Worker**。
- **邊界：** RX Event 邊界不是設備 Frame，不提供協定解碼、Replay 或 Orchestrator 的 Capture Buffer。

## 調度器整合

調度器使用 Manifest、Ready Endpoint、Job Result 及關閉證據。Serial 不負責 Recipe、Template、排程、Capture Buffer 或 Workflow 政策。現有整合區分普通 Foreground 命令及選用 RX Streaming 路徑，以 [Serial Orchestrator Workflow Contract](../contracts/serial-orchestrator-workflows.md) 為準。HTTP 受理回覆不等同完成；依合約保存原生 Terminal Result 或 Status Snapshot。Send 失敗可能已有部分資料抵達設備，不可僅因回覆遺失就自動重送。

## 輸出格式

| 介面 | 版本 | 行為 |
| --- | --- | --- |
| Manifest | `schema_version: 2` | 靜態物件，無 Timestamp/Ok 或 I/O |
| 單次 JSON／JSONL | `schema_version: 2` | 一個完整物件／恰一物件行 |
| Worker HTTP 與 Runtime JSONL | `schema_version: 3` | Common v3-only，單一 Run ID、事件與 Endpoint |
| Sequence 檔案 | `sequence_version: 1` | 獨立持久格式 |

Manifest 以外的單次 JSON／JSONL 結果物件包含 `event`、`schema_version: 2`、UTC `timestamp_utc` 與 `ok`；Serial 單次保留原欄位與 Port，TCP 加 Transport 及 Settings。TX/RX 使用無分隔的小寫 Hex 與位元組數。Sequence Result 為已完成 Step 及邏輯 Transcript，非線路擷取。見 [CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md)。

Worker JSONL Runtime Event 使用 `event`、`schema_version: 3`、`timestamp_utc` 與 `run_id`。Worker HTTP 回應使用 Schema 3，欄位依 Endpoint 而異：`GET /status` 包含觀察時間戳記，Command 與 Stop 回應則無 Runtime Event 或時間戳記。Worker JSONL 的 `job_finished`、`summary` 及 Serial 的結構化 `error` 包含 `ok`，並非每個事件都包含；HTTP Status 回應可包含具有自身 `ok` 的工作終態快照。見 [Serial Worker Contract](../contracts/serial-worker-contract.md)。

| 人工呈現 | 適用 |
| --- | --- |
| hex / text / both | receive、query、sequence run；亦適用持續 Terminal／Auto TX |
| stream / hex-stream | 僅 Terminal／Auto TX |
| JSON／JSONL | 支援機器輸出的單次指令；不含 Terminal／Auto TX |
| Worker JSONL | stdout 機器事件、stderr 診斷 |

人工 Hex 為大寫空白分隔；人工 Text 跳脫控制字元並做 Lossy UTF-8 解碼。`--rx-display` 不改變機器資料。

## 結束代碼與錯誤

| 結束代碼 | 意義 |
| --- | --- |
| 0 | 操作、驗證或 Dry-run 成功；不代表實體協定已驗證 |
| 2 | 參數/Parser、輸入/檔案輸入、驗證或 Sequence 輸入失敗 |
| 3 | 連線、探索、Timeout、設備 I/O、執行或 Help 開啟錯誤 |

Clap 可能在機器處理開始前輸出 stderr。機器處理開始後，單次錯誤物件包含 `ok: false`、`command`、`message`、`exit_code` 與可用 Partial 欄位。Sequence StepRunner 失敗包含失敗 Step 與已完成證據。單次 stdout 中斷不 Panic／Retry：原成功轉 Exit 3，原失敗保持原 Exit Code。普通 Worker Job 失敗不一定為 Worker Fatal Exit，須分別查看 Terminal、Summary 與程序 Exit。

## 使用範例

使用小型本機檔案及上方 Sequence JSON 範例。以下 Dry-run 與 Simulation 不開啟實體埠或設備 Socket。準備非空本機測試檔 `payload.bin`，將上方 UART Sequence 範例保存為 `sequence.json`。

```sh
serial-tool send --port COM4 --baud 115200 --hex "00 FF 0D 0A" --dry-run --format jsonl
serial-tool send --port COM4 --baud 115200 --file payload.bin --dry-run --json
serial-tool receive --transport tcp --host 127.0.0.1 --tcp-port 5025 --max-bytes 256 --dry-run --json
serial-tool sequence validate --file sequence.json --json
serial-tool sequence run --file sequence.json --mode simulate --simulation-profile-id loopback-v1 --json
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --text "OK" --interval-ms 1000
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

Terminal 以 EOF/Ctrl+C 結束、Auto TX 以 Ctrl+C 結束；每個 Worker 使用其 Ready 的 `stop_url` 並讀取 JSONL 至結束。不能預期第一個 Worker 未收到 Stop 即自行結束並執行第二個。

## 停止與資源清理

- 單次與 Sequence Run 完成／失敗時釋放 Transport，解析成功不等同 I/O 已完成。
- Terminal EOF/Ctrl+C 與 Auto TX Ctrl+C 中斷持續連線，阻塞呼叫可能延後結束。
- Worker Stop 只表示受理；普通執行中 Job 不會中斷，send-file 在分塊邊界合作停止除外；不送設備特定 Bytes、不提供通用 Job Cancel 或隱含重送。
- Worker stdout 遺失時拒絕新工作、釋放資源，不重送 TX。無法送出 Accepted/Started 事件的 Job 不開始；未能送出的 Terminal/Summary 不重送。保留原已知 Terminal 證據並查看實際 Process Exit。

## 測試與驗證

先使用聚焦 CLI 證據（Help、Dry-run、Simulation、現有測試）再執行適用 Workspace Baseline。在 Repository 根目錄：

```sh
cargo test -p serial-tool-cli --locked
cargo test --workspace --locked
```

遵循 [AGENTS.md](../../AGENTS.md) 與 [Testing Guidelines](../testing-guidelines.md)。Windows Release Acceptance 為獨立無硬體封裝門檻，不適用 README-only 檢查；Live COM/TCP 需另行授權。

## 安全與限制

- 明確指定連線設定，不從範例推論實際 COM 埠或外部 TCP 目的地。
- 避免機器輸出與 Log 包含敏感資料；單次送檔 Hex 可能揭露整份檔案。Worker send-file 回報確認數量，不顯示 Payload。
- 不保證設備協定 ACK，無 TCP Server、TLS、永久 Job History、自動重連或通用取消。Simulation 不驗證實機。
- 不保證任意大量速率的 Streaming 或 Replay；使用符合觀測速率的 Consumer。

## 疑難排解

| 現象 | 檢查 |
| --- | --- |
| 埠遺失或無法開啟 | `list-ports`、設備/Driver、其他 Terminal 可能占用、權限 |
| 位元組不如預期 | UART Baud/Data/Parity/Stop/Flow；精確 UTF-8 與 Hex；不自動加行尾 |
| TCP 拒絕／逾時／EOF | Host 及 Port（不是 URL），Connect 與 I/O Timeout；EOF 為斷線而非 Idle Timeout |
| 空或無效 Hex／File | 非空 Payload、成對 Hex 數字、可讀取檔案 |
| 無效旗標 | 依命令 Help 與 Transport/Payload/Delimiter/Output 互斥選項 |
| Sequence 拒絕 | v1 JSON、唯一 ID、讀取上限、Transport/設定比對；Run 前 Validate |
| Worker 未 Ready／Job 失敗 | Profile、設備資源、Bind、JSONL Error 與 Summary；HTTP 受理非 Terminal 證據 |
| 不支援 Profile 或命令 | periodic-rx-v1 限 Streaming Simulation；Streaming 拒絕 receive/query/run-sequence |
| Stop 延遲 | 受理的 Job／目前 I/O 可能需等待完成；觀察最終證據 |
| Output Pipe 失效 | 不盲目重送 TX；查看 Exit Status 與已知 Terminal 證據 |
