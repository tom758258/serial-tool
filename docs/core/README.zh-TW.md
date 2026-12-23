# Serial Tool Core

`serial-tool-core` 是 CLI／Worker 與 Tauri Desktop Backend 共用的 Rust 通訊與執行函式庫。本文件提供 Core 權責、公開介面、通訊設定、Runtime 行為與驗證的技術參考。

## 用途與責任

| 元件 | 權責 |
| --- | --- |
| Core | UART／COM 與 Raw TCP Client I/O、設定、Transport、Session 緩衝區、Simulation、Persistent Runtime、Sequence 驗證與執行 |
| CLI | 參數解析、Terminal 呈現、單次結果序列化 |
| Worker | HTTP 控制面、Job 受理、JSONL 生命週期及 Common v3 映射 |
| Desktop | Tauri IPC、React 狀態、在地化、對話框及明確匯出 |

各 Adapter 共用相同的 Core 規則。Core 不解析 CLI Flags、不實作 Worker HTTP／JSONL、不渲染 React 或管理 Tauri 視窗；亦非調度器、Workflow Engine、資料庫或設備特定協定實作。

## 套件內容

Package：`serial-tool-core`（Rust Crate Import `serial_tool_core`），內部 Cargo Workspace 成員，Edition 2024。

| 模組（位於 `crates/serial-tool-core/src/`） | 權責 |
| --- | --- |
| `lib.rs` | 模組宣告及公開 Crate 介面 |
| `config.rs` | Serial／TCP 設定、列舉與驗證 |
| `discovery.rs` | 序列埠探索與裝置 Metadata |
| `transport/mod.rs` | 共用 Transport 抽象 |
| `transport/serial.rs` | Serialport UART／COM |
| `transport/tcp.rs` | Raw TCP Client |
| `transport/simulation.rs` | 記憶體 Loopback 與週期性 RX 模擬器 |
| `session.rs` | Transport Read/Write、RX 緩衝區及 Delimiter/Fixed/Idle 讀取 |
| `runtime.rs` | 持續連線、Owner Thread、Auto TX、Continuous RX 與操作受理 |
| `step.rs` | Step 驗證器、Runner、Result 及 Transcript |
| `sequence.rs` | Sequence v1 JSON、Transport 比對及載入／儲存 |
| `error.rs` | 共用錯誤及部分 RX 細節 |

## 介接層邊界

- 一般 CLI 為單次操作開啟 Transport，或僅驗證計畫而不開啟。
- Terminal、Auto TX、Desktop 使用 `runtime::PersistentRuntime`；Worker 管理自己的持續 HTTP／JSONL Session，並共用 Core I/O／StepRunner。
- 一條連線只有一個 I/O Owner；Continuous RX 不與 `StepRunner` 搶讀。Adapter 不得另建重複的 Reader。
- Core Rust 結果型別並非機器 JSON Schema。序列化、命令名稱及生命週期請參閱各 Adapter 合約。

## 公開介面

Crate Root 重新匯出共用型別；Runtime 介面位於 `serial_tool_core::runtime`。

| 公開介面 | 用途 |
| --- | --- |
| `SerialSettings`、`TcpSettings`、`DataBits`、`Parity`、`StopBits`、`FlowControl` | 型別化設定與驗證 |
| `list_ports()`、`PortInfo`、`PortType`、`UsbInfo` | 探索序列埠，不開啟連線 |
| `Transport`、`SerialTransport`、`TcpTransport`、`SimulationTransport` | 共用位元組 I/O 與 Transport 實作 |
| `SerialSession<T>` | 包裝 Transport 並持有 RX 緩衝區 |
| `runtime::PersistentRuntime`、`Mode`、`Event`、`RuntimeError` | 連線 Session 操作與通知 |
| `Sequence`、`SequenceSerialConfig`、`SequenceTcpConfig`、`SequenceTransport`、`SequenceError` | Sequence v1 模型、驗證及保存 |
| `StepId`、`InvalidStepId`、`Step`、`StepKind`、`validate_steps`、`ValidationError`、`ValidationReason`、`MAX_READ_BYTES` | 執行前驗證定義的 Step |
| `StepRunner`、`RunReport`、`RunError`、`ExecutionFailure`、`FileTransfer`、`StepResult`、`StepOutcome` | 執行及回報已完成工作與失敗 |
| `Direction`、`Transcript`、`TranscriptEntry`、`Error` | 邏輯位元組證據與錯誤 |

## 傳輸層架構

| Transport | 開啟／連線 | Raw I/O |
| --- | --- | --- |
| Serial | `SerialTransport::open` 與 `SerialSettings` | 驅動程式 UART |
| TCP | `TcpTransport::connect` 與 `TcpSettings` | TCP 位元組串流 Client |
| Simulation | `SimulationTransport` 建構方法 | 記憶體位元組，不開啟實體資源 |

所有 Transport 共用 Read、Write、Flush 邊界。TCP 支援 IPv4、IPv6、Hostname，但不提供 TCP Server、TLS、Framing、應用協定解碼或自動重新連線。Serial 裝置可用性取決於 OS／Driver；連線成功不代表設備協定已驗證。

## UART／COM 通訊

Core 的 `SerialSettings` 不提供隱含預設建構方法。CLI／Desktop 提供各自輸入預設值，Sequence v1 則要求明確線路設定。

| 欄位 | Core 受理條件 | CLI 預設 | Desktop 初始值 |
| --- | --- | --- | --- |
| `port` | 連線名稱不可為空 | Live 必填 | 空，需選擇埠 |
| `baud_rate` | 正 `u32` | 必填 | 115200 |
| `data_bits` | 5、6、7、8 | 8 | 8 |
| `parity` | none、odd、even | none | none |
| `stop_bits` | 1、2 | 1 | 1 |
| `flow_control` | none、software、hardware | none | none |
| `timeout` | Driver I/O 的 Duration | 1000 ms | 1000 ms |

UART Timeout 可為 0，其實際語意由 Driver 決定。Core 受理的 Baud 仍可能不受特定 Driver 或設備支援。探索包括 USB VID/PID 及選用身分字串，但不開啟埠或驗證設備相容性。

## TCP 用戶端

| 欄位 | 受理條件 | `TcpSettings::default()`／Adapter Timeout 預設 |
| --- | --- | --- |
| `host` | 非空 IP 或 Hostname，不可為 URL | 空（Live 輸入） |
| `port` | Live 為 1–65535 | 0（Live 輸入） |
| `connect_timeout` | 正整數毫秒 | 3000 ms |
| `io_timeout` | 正整數毫秒 | 1000 ms |

Connect 與 I/O Timeout 不同。後者共用於 Read 及 Write，不是整個 Sequence 的 Deadline。Live 連線可能解析 Hostname；Dry-run 與 Simulation 不解析 DNS 或開啟 Socket。TCP Simulation 驗證 Timeout，不要求 Host 或 Port。

TCP 發生 EOF 並非 Timeout。連線不能再用；Delimiter Read 可能保留部分位元組作為失敗證據。Write 或 Flush 失敗不代表遠端一定未收到任何位元組。

## Session 與原始資料傳輸

| `SerialSession<T>` 方法 | 行為 |
| --- | --- |
| `new(transport)` | 建立一個包含 RX Buffer 的 Session |
| `write_all(bytes)`、`flush()` | 寫入 Raw Bytes 並明確 Flush |
| `read(buffer)` | 優先回傳緩衝資料，否則由 Transport 讀取 |
| `read_until(delimiter, max_bytes)` | 讀取至 Delimiter，保留尾端資料 |
| `read_fixed_length(expected_bytes)` | 要求精確接收位元組數 |
| `read_until_idle(idle_gap, max_bytes)` | 收到資料後遇靜默間隔完成，受上限限制 |
| `consume_reported_rx(partial)` | 消費相符且已回報的 Partial RX |
| `buffered_len()`、`discard_buffered_rx()`、`transport()` | 查看緩衝區、明確捨棄及存取 Transport |

讀取上限須為正；StepRunner／Adapter 上限 `MAX_READ_BYTES = 1048576`。成功的 Delimiter Read 包含分隔符。多次讀取逾時或超限可能提供 Partial RX；緩衝區資料不一定已全部回報。部分資料的消費語意以對應 Adapter 合約為準。

Raw Bytes 是 authoritative 資料。Core 不自動加行尾或將原始資料轉成文字；UTF-8／Hex 呈現與使用者選擇的行尾由 Adapter 負責。

## 持續連線執行環境

Runtime 在 UART、TCP 或 Simulation 連線期間持有 Session：

1. 驗證設定，連線所選 Transport。
2. 啟動單一 Owner Thread 並送出 `Connected`。
3. 在操作受理前保留 Send／Periodic／Sequence 互斥權。
4. 同一 Owner 處理命令及讀取可用 RX。
5. 停止週期工作或 Disconnect、釋放連線並送出 `Disconnected`；致命 I/O 也送出 `ConnectionError`。

| Runtime 方法 | 用途 |
| --- | --- |
| `connect`、`connect_tcp` | 選擇 Live 或 Loopback Simulation |
| `connect_simulation`、`connect_tcp_simulation` | 明確提供 SimulationTransport |
| `send` | 單次 Send 並 Flush |
| `start_periodic`、`stop_periodic` | 啟動或停止週期性 Payload |
| `run` | 比對 Sequence 並由 Owner 執行驗證及工作 |
| `disconnect` | 要求中斷連線並 Join Owner |

Event Callback 在 Owner Thread 執行，須迅速返回，不可呼叫會阻塞的 Runtime 方法。

## 持續接收與自動傳送

Monitor 先確認 Session Buffer 與 Transport 待接收 RX；無資料時短暫等待，下次監控讀取前先考慮命令。

| 操作 | 閒置 | Send／File TX 中 | Auto TX 中 | Sequence 中 |
| --- | --- | --- | --- | --- |
| Manual Send 或 Send File（Adapter） | 受理 | Busy | Busy | Busy |
| Start Auto TX | 受理 | Busy | Busy | Busy |
| Run Sequence | 受理 | Busy | Busy | Busy |
| Continuous RX Monitor | 啟用 | 同一 Owner，工作間恢復 | 寫入間持續 | 暫停至執行完成 |
| Stop Auto TX | 無新 TX | Owner 處理要求 | 停止週期排程 | 可能等待 Owner |
| Disconnect | 釋放 Session | 等待 Owner | 結束迴圈 | 等待目前 Sequence |

互斥 Send／Run 會拒絕而非排隊。Auto TX 第一筆立即傳送；Interval 為正整數毫秒，從每次 Send／Flush 完成後起算，不補發錯過的週期。Sequence 非致命失敗後恢復監控，致命 Read／Write／Flush 或斷線錯誤則結束連線。不提供逐步立即取消、Retry 或 Resume。

## 模擬模式

| Profile | 行為 |
| --- | --- |
| `loopback-v1` | 迴送原始 TX 位元組，不開啟 COM 或 TCP Socket |
| `periodic-rx-v1` | 約每 100 ms 遞增的四位元組 Big-endian 計數，不回顯 TX |

| 入口 | Loopback | Periodic RX |
| --- | --- | --- |
| Terminal／Auto TX／Sequence run | 支援 | 不支援 |
| Desktop Simulation | 支援 | 不支援 |
| Ordinary Worker | 支援（緩衝供後續讀取） | 不支援 |
| Streaming Worker | 支援（送出 RX Event） | 支援 |
| 單次 send/receive/query | 無 Simulation Mode，使用 Dry-run | 不支援 |

Core 模擬器可重用，但各 Adapter 宣告的支援範圍才是入口的權威依據。Simulation 不等同 Live 硬體驗證。

## Sequence 與步驟執行

Sequence v1 使用精確整數 `sequence_version: 1`、`transport: {type, settings}` 與非空 `steps`。不支援舊根欄位 `serial`，根、Transport、Settings 不接受未知欄位。UART 保存六項線路設定，TCP 僅保存 `io_timeout_ms`；不保存 COM Port、TCP Host/Port、Connect Timeout、執行模式或 Simulation Profile。

| Step | 必填欄位 | 執行 |
| --- | --- | --- |
| `send_text` | `text` | 精確 UTF-8，不自動加行尾 |
| `send_bytes` | `hex` | 精確 Raw Bytes |
| `send_file` | `path` | 本機磁碟絕對路徑，執行時傳送原始資料 |
| `wait` | `duration_ms` | 非負整數毫秒 |
| `read` | `max_bytes` | 一次有界讀取 |
| `read_until` | `delimiter_hex`、`max_bytes` | 讀取至分隔符且包含分隔符 |
| `repeat` | `count`、`steps` | 正數次數、循序巢狀 Step |

- ID 在整棵樹唯一，使用小寫 ASCII 字母、數字及非空連字號分段。空 Send／Delimiter、無效 Hex、ID、Read Bound 會遭拒絕。
- Load／Save／Validate 檢查路徑語法，不開啟 send_file Payload 來源檔案或設備。File Step 要求執行主機本機磁碟絕對路徑（Windows 拒絕 UNC 和設備 Namespace 路徑），執行時須為可讀取、非空的普通檔案。
- StepRunner 在既有 Session 執行，不新增 I/O Owner。檔案傳送使用一個 4096 bytes Buffer、逐塊 Write+Flush；不建立來源檔案 Snapshot，傳送中不應修改該檔。
- UART Sequence 設定必須符合目前六項線路設定；TCP I/O Timeout 須符合目前連線。不符時執行前拒絕；不隱含重連或改變目前設定。

## 結果與傳輸紀錄

| 型別 | 證據 |
| --- | --- |
| `RunReport` | 已完成的 `step_results` 及邏輯 `transcript` |
| `StepResult`／`StepOutcome` | Step ID、寫入位元組數、讀取位元組、指定等待或已完成 Repeat 次數 |
| `TranscriptEntry` | 包含 Step ID 及 Raw Bytes 的已完成邏輯 TX／RX |
| `ExecutionFailure` | 失敗 Step ID、先前 Report、底層錯誤及選用檔案傳送進度 |
| `FileTransfer` | 檔名、已知初始大小及已確認 Flush 的位元組數 |

已完成的子 Step 依執行順序呈現。失敗 Step 不屬已完成結果，後續不執行。File Send Payload 永不出現在 Sequence Transcript；成功及失敗檔案傳送以數量而非完整檔案內容回報。Transcript 是邏輯證據而非實體線路擷取，確認的數量不是遠端 ACK。

## 錯誤處理與資源清理

- `Error` 區分無效設定、探索／開埠／連線、檔案、Read、Write、Flush、Timeout、Read Limit 失敗。存在時 `partial()` 回報原始 Partial RX。
- Timeout 本身不一定讓連線失效。TCP EOF 或致命 I/O 執行連線清理；停止 Monitor，不自動重連。
- `RuntimeError::Busy` 拒絕互斥操作，`Disconnected` 表示無 Active Owner。Sequence 驗證與執行錯誤在 `RunError` 中區分。
- 清理停止 Owner 工作及釋放 Transport，不發送設備特定 Shutdown Bytes。Disconnect 可能等待進行中的阻塞 I/O 或 Sequence。Write／Flush 失敗不代表遠端收到 0 bytes。
- 錯誤、部分結果與清理狀態由各 CLI／Worker／Desktop Adapter 轉換。不能僅因 Adapter 回傳結構化失敗報告，就推論執行成功。

## 開發與驗證

從 Repository 根目錄執行：

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
```

聚焦 Core 修改時使用 `cargo test -p serial-tool-core --locked`；`crates/serial-tool-core/tests/` 既有測試涵蓋 Transport、Session 及執行合約。預設測試使用 Simulation／本機 Socket，不需實體裝置，不代表 Live 驗證。Desktop 獨立 Cargo Workspace 不在上述根目錄命令範圍。聚焦驗證遵循 [AGENTS.md](../../AGENTS.md) 及 [Testing Guidelines](../testing-guidelines.md)。

## 相關文件

- [專案 README](../../README.zh-TW.md)
- [CLI README](../cli/README.zh-TW.md)
- [Desktop README](../desktop/README.zh-TW.md)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Serial CLI JSON / JSONL Contract](../contracts/serial-cli-jsonl-contract.md)
- [Serial Worker Contract](../contracts/serial-worker-contract.md)
