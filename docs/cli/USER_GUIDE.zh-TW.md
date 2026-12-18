# Serial Tool CLI 使用指南

本指南提供已安裝 `serial-tool` CLI 的日常操作方式。進階選項請見 CLI README，各指令接受的參數以 `serial-tool <command> --help` 為準。可使用 `serial-tool user-guide` 開啟英文離線指南，或使用 `serial-tool user-guide --lang zh-TW` 開啟繁體中文指南。

## 選擇操作介面

Windows 發行版提供兩個使用者操作入口，請依操作需求選擇。

| 程式 | 用途 |
| --- | --- |
| `serial-tool.exe` | CLI 指令、腳本與自動化。 |
| `Serial Tool.exe` | 以桌面介面操作 COM／TCP 通訊。 |

本指南說明 CLI。若要使用圖形介面，請在同一個發行版資料夾中啟動 `Serial Tool.exe`，再點選右上角的「說明」（`Help`），即可開啟隨附的離線 Desktop 使用指南。

## 1. 啟動與確認 CLI

使用 Windows 發行版時，請在 `serial-tool.exe` 所在資料夾開啟 PowerShell，執行：

```powershell
.\serial-tool.exe --help
.\serial-tool.exe --version
.\serial-tool.exe list-ports
.\serial-tool.exe manifest --json
```

若 `serial-tool` 已加入 `PATH`，可使用下文不含路徑前綴的 `serial-tool` 指令；開發時則可從 Repository 根目錄使用 `cargo run -p serial-tool-cli -- <command>`。

`list-ports` 只列舉本機 COM 埠，不開啟設備。`manifest --json` 用於機器整合，不是實體設備探測。

## 2. 選擇 COM 或 TCP

UART 是預設傳輸；實機操作必須選擇正確 COM 埠與鮑率：

```sh
serial-tool send --port COM4 --baud 115200 --text "STATUS?"
```

TCP 僅是原始位元組串流 **Client**；指定 Host／IP 與設備 Port，不要輸入 HTTP URL：

```sh
serial-tool send --transport tcp --host 127.0.0.1 --tcp-port 5025 --hex "AA 55"
```

| 傳輸 | 預設設定 |
| --- | --- |
| UART | 8 資料位元、無同位檢查、1 停止位元、無流量控制、1000 ms 逾時 |
| TCP | 3000 ms 連線逾時、1000 ms 共用 I/O 逾時 |

不可混用 UART／TCP 專用參數。UART 逾時（`--timeout-ms`）可為 `0`，其語意交由驅動決定；TCP Connect 與 I/O 逾時須為正。TCP 不負責封包切分或自動重連。

## 3. 傳送、接收、查詢與 Dry-run

```sh
serial-tool send --port COM4 --baud 115200 --hex "00 55 AA FF 0D 0A"
serial-tool send --port COM4 --baud 115200 --file payload.bin
serial-tool receive --port COM4 --baud 115200 --max-bytes 256
serial-tool query --port COM4 --baud 115200 --text "STATUS?" --until-text "OK" --max-bytes 1024
serial-tool send --port COM4 --baud 115200 --hex "AA 55" --dry-run --json
```

- **輸入：** `send` 的 `--text`、`--hex`、`--file` 必須擇一；`query` 需指定一種 Text／Hex Payload 與一種 Text／Hex Delimiter，不支援檔案。
- **Text／Hex：** `--text` 原樣傳送 UTF-8，**不自動加 CR／LF**；使用 Hex 可指定非文字位元組。
- **Raw File：** Raw File 不改變檔案內容。
- **機器輸出的檔案回顯：** `send --file` 搭配機器輸出（`--json` 或 `--format json|jsonl`）時，`tx_hex` 會包含整份檔案的 Hex（每 byte 兩字元）；避免以此形式處理大檔或敏感檔，或改用不回顯 Payload 的 Worker `send-file`。
- **Dry-run：** Dry-run 僅驗證，不開啟 COM 或 TCP。

`receive`、`query`、`sequence run` 的 `--rx-display hex|text|both` 只影響人類可閱讀的呈現；JSON／JSONL 仍保持原始位元組機器欄位。輸出與 Exit Code 詳 CLI Machine Contract。

## 4. 互動式終端機

```sh
serial-tool terminal --mode live --port COM4 --baud 115200
serial-tool terminal --transport tcp --mode live --host 127.0.0.1 --tcp-port 5025
serial-tool terminal --mode simulate --baud 115200 --simulation-profile-id loopback-v1
```

- **連線：** Terminal 保留單一連線、持續接收 RX，也可由鍵盤輸入 TX。
- **輸入與顯示：** 按 Enter 送出一行；透過 `--tx-format text|hex`、`--line-ending none|lf|crlf` 控制輸入，透過 `--rx-display hex|text|both|stream|hex-stream`（預設 `hex`）和 `--tx-display hex|off`（預設 `hex`）控制畫面。
- **離開：** Ctrl+C 或 EOF 可離開。

若只希望把 RX 文字／Hex 呈現重新導向至檔案：

```sh
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display stream --tx-display off > rx.txt
serial-tool terminal --mode live --port COM4 --baud 115200 --rx-display hex-stream --tx-display off > rx.hex
```

`stream` 輸出連續 RX 文字，`hex-stream` 輸出以空白分隔的大寫 Hex；生命週期與錯誤輸出到 stderr。這些是**顯示用串流**，不是 Raw Binary Capture 或機器 JSONL 協定。

## 5. 週期性自動傳送

```sh
serial-tool auto-tx --mode live --port COM4 --baud 115200 --hex "AA 55" --interval-ms 500
serial-tool auto-tx --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --file payload.bin --interval-ms 1000
```

- **Payload 與間隔：** 指定一種非空的 Text／Hex／File Payload 與正整數毫秒間隔。
- **時序：** 第一筆立即送出，下一次間隔從前一筆傳送結束後起算。
- **檔案與停止：** 檔案在連線前讀取一次，過程中持續接收 RX，按 Ctrl+C 結束。
- **限制：** `auto-tx` 不提供 Dry-run 或 JSON／JSONL 模式。

## 6. Sequence 檔案

Sequence 是包含 `sequence_version: 1`、`transport.type/settings` 與有序步驟的 JSON；步驟為 `send_text`、`send_bytes`、`send_file`、`wait`、`read`、`read_until`、`repeat`。例如建立 `sequence.json`：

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

TCP Sequence 改用 `"transport":{"type":"tcp","settings":{"io_timeout_ms":1000}}`，執行時指定 `--transport tcp --host HOST --tcp-port PORT`。其 CLI 選項 `--connect-timeout-ms` 預設 3000 ms 且須為正（Simulate 亦接受且須為正，即使不開啟連線），與檔案內的 `io_timeout_ms` 不同；Serial Sequence Run 禁用 `--connect-timeout-ms`。Sequence 不儲存設備資源或執行模式；Validate 不會開啟連線。正式格式詳 Sequence Contract。

- **路徑與順序：** send_file 步驟使用執行主機上的本機磁碟絕對路徑（Windows 不接受 UNC／網路共用路徑），可與 Wait、Read、Repeat 等步驟交錯安排。
- **執行與驗證：** 執行到該步驟時以每次至多 4096 bytes 分塊傳送原始檔案資料；Validate 僅檢查路徑格式，不開啟檔案。
- **結果：** 結果包含檔名、初始檔案大小及已確認寫入位元組數，不保存檔案完整內容或該步驟的 TX Transcript。
- **Worker：** 普通 Worker 的 run-sequence 使用 Worker 主機可存取的本機磁碟絕對路徑（Windows 不接受 UNC／網路共用路徑），不會上傳檔案。

## 7. Worker 與 Streaming

若要讓其他程式透過持續運作的程序操作：

```sh
serial-tool worker --mode live --port COM4 --baud 115200 --control-port 0
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id loopback-v1 --control-port 0
serial-tool worker --transport tcp --mode simulate --simulation-profile-id loopback-v1 --control-port 0
```

Worker 提供僅本機可用的 HTTP 控制面及 JSONL Event。普通 Worker 支援 `send`、`send-file`、`receive`、`query`、`run-sequence`，同時只有一個 Active Job。若要讓模擬設備主動產生 RX，需明確開啟 Streaming：

```sh
serial-tool worker --mode simulate --baud 115200 --simulation-profile-id periodic-rx-v1 --streaming --control-port 0
```

`periodic-rx-v1` **只供 Streaming Simulation Worker** 使用，不迴送 TX。Streaming Worker 只接受 `send`、`send-file`；RX Event 是原始位元組區段，不保證對應封包。HTTP 接受不代表 Job 完成；Worker Stop 接受也不代表程序已結束。`/stop` 不中斷進行中的普通 Job（`send-file` 在分塊間合作停止除外），長逾時下 Shutdown 會等進行中的 Job 結束。詳 Worker Contract。

### 普通 Worker 的 RX 完成模式

`receive_mode` 可省略。`query` 先 TX 後 RX，不支援 `single`。

這些是供 Orchestrator 使用的 Worker 能力，不代表獨立 CLI、Desktop 或 Sequence 新增相同模式。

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

確切 JSON 參數與結果請參閱 Serial Worker Contract。

## 8. 常見問題及限制

- **收不到資料：** 確認 COM 埠／TCP 目標、鮑率與線路設定，以及設備實際回應格式；單次讀取逾時不必然表示斷線。
- **文字顯示異常：** 切換 Hex；原始設備位元組才是依據，無效 UTF-8 在顯示時可能被替代。
- **行尾錯誤：** `send --text` 不會自動加入 CR／LF；可用明確 Hex 或互動式 Terminal 的 Line Ending。
- **傳輸參數不符：** TCP 不接受 UART 的 `--port`／`--baud`，UART 不接受 TCP 的 `--host`／`--tcp-port`。
- **沒有硬體：** Terminal、Auto TX、Sequence Run、Worker 可使用適用的 `loopback-v1`；單次操作則利用 Dry-run 驗證，並非模擬收發。
- **Sequence 無法執行：** 確認 JSON 的 Transport／Settings 與執行環境一致，且不使用舊的根欄位 `serial`。
- **Streaming 命令遭拒：** `receive`、`query`、`run-sequence` 只供非 Streaming Worker。

Serial Tool 不會自動重送失敗資料、解碼設備協定或建立 Capture 資料庫。詳細指令與限制見 CLI README。
