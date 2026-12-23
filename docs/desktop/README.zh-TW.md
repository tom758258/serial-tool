# Serial Tool Desktop

Serial Tool Desktop 是以 Windows 為優先的 Tauri 2、React、TypeScript 與 Vite 應用程式。本 README 說明開發設定、整合及 Runtime 邊界。日常操作請參考 [Desktop 使用指南](USER_GUIDE.zh-TW.md)。

## 快速導覽

- [用途與架構](#用途與架構)
- [套件與進入點](#套件與進入點)
- [前端模組分工](#前端模組分工)
- [環境與安裝](#環境與安裝)
- [啟動 Desktop](#啟動-desktop)
- [Windows 桌面程式](#windows-桌面程式)
- [使用者介面總覽](#使用者介面總覽)
- [執行模式](#執行模式)
- [連線設定](#連線設定)
- [基本操作流程](#基本操作流程)
- [終端操作](#終端操作)
- [自動傳送](#自動傳送)
- [原始檔案傳送](#原始檔案傳送)
- [持續接收與顯示](#持續接收與顯示)
- [序列編輯與執行](#序列編輯與執行)
- [資料匯出](#資料匯出)
- [Runtime 與狀態管理](#runtime-與狀態管理)
- [中斷連線與資源清理](#中斷連線與資源清理)
- [Tauri 命令參考](#tauri-命令參考)
- [Channel、事件與結果](#channel事件與結果)
- [語言與外觀](#語言與外觀)
- [離線說明](#離線說明)
- [開發與建置](#開發與建置)
- [測試與驗證](#測試與驗證)
- [安全與限制](#安全與限制)
- [疑難排解](#疑難排解)
- [文件導覽](#文件導覽)

## 用途與架構

Desktop 為直接使用 `serial-tool-core` 的 Tauri 2 + React／TypeScript／Vite Adapter，管理原生 UI 及操作，不另建 Transport Engine。不同於 Python 工具的 WebUI，設備 I/O 不經本機 HTTP Server、CLI／Worker 子程序。Browser-only Vite 是開發畫面，非可獨立通訊的應用程式。

## 套件與進入點

| 路徑 | 權責 |
| --- | --- |
| `apps/desktop/package.json` | npm Scripts、鎖定前端相依 |
| `apps/desktop/src/main.tsx` | React Bootstrap 及 i18n Provider |
| `apps/desktop/src/App.tsx` | UI 組合及操作狀態 |
| `apps/desktop/src/SequenceEditor.tsx` | Sequence 編輯器 |
| `apps/desktop/src-tauri/Cargo.toml` | 獨立 Rust Package、直接相依 Core |
| `apps/desktop/src-tauri/src/main.rs` | Tauri 啟動、Commands、對話框與關閉 |
| `apps/desktop/src-tauri/src/runtime.rs` | SessionManager、DTO 轉換及關閉協調 |
| `apps/desktop/src-tauri/src/webview2.rs` | Windows WebView2 啟動檢查 |
| `apps/desktop/src-tauri/tauri.conf.json` | 視窗、前端建置及 Bundle 設定 |

Rust Package 為 `serial-tool-desktop`，Windows 執行檔 `Serial Tool.exe`。Tauri Crate 有獨立 Cargo Workspace 及 Lockfile。

## 前端模組分工

| `apps/desktop/src/` 下模組 | 權責 |
| --- | --- |
| `main.tsx` | React 入口及 Provider |
| `App.tsx` | 連線模式/設定、提示、Terminal、目前 Sequence／最後 Result 及明確匯出 |
| `SequenceEditor.tsx` | Draft Tree Editor、Transport 不符及設定呈現 |
| `model.ts` | DTO 型別、數值驗證、Sequence Helpers、位元組及文字呈現 |
| `i18n/` | 英文及繁中字典／Provider／語言保存 |
| `styles.css` | UI 版面與亮暗呈現 |

前端透過 Native Command 呼叫；設備狀態、I/O 錯誤、Sequence 驗證及執行屬 Core。前端驗證改善即時回饋，不取代 Backend 驗證。

## 環境與安裝

安裝 Rust 1.94 以上（目前 Tauri 2.13 的鎖定 Desktop 相依需求）、Node.js、npm、Tauri 2 平台需求。CI 使用 Node.js 24；Rust Package 使用 Edition 2024。

在 `apps/desktop` 執行：

```sh
npm ci
```

使用 Lockfile；不需要 Python、Electron 或 FastAPI。Windows 使用系統提供的 Microsoft Edge WebView2 Runtime。

## 啟動 Desktop

於 `apps/desktop` 執行：

```sh
npm run dev
npm run tauri -- dev
```

兩者為不同入口：`npm run dev` 僅啟動 Vite（`http://localhost:5174`），啟動 Tauri dev 前須停止，Tauri 將執行自己的 Vite Command。需要 IPC／對話框或 Native Backend 的控制項在 Vite-only Browser 無法正常操作。

## Windows 桌面程式

- **Runtime 檢查：** 建立 Tauri 視窗前檢查 WebView2。
- **缺少 Runtime：** 原生 Windows 對話框提供 Yes 開啟 [Microsoft WebView2 網頁](https://developer.microsoft.com/microsoft-edge/webview2/) 或 No 結束；兩種選擇均不建立應用 WebView。
- **安裝：** 不打包下載、不自動安裝；安裝後重新啟動。
- **其他啟動錯誤：** 若檢查通過但初始化失敗，原生對話框呈現 Tauri 錯誤。
- **發行套件：** `scripts/build-all.ps1` 從各 Cargo Release 輸出產生 `dist/windows-x64/serial-tool.exe` 及 `dist/windows-x64/Serial Tool.exe`，Desktop 不靠 CLI 執行檔操作連線。

原始碼 Tauri Build 與普通 Windows Builder 不等同 Release Acceptance。另行管理的封裝門檻見 Root README。

## 使用者介面總覽

| 區域 | 功能 |
| --- | --- |
| Header | 語言、外觀與離線 Help；Native 可用時顯示版本 |
| Connection Panel | Live/Simulation、UART/TCP、資源、設定、連線/斷線 |
| Terminal Tab | 手動 Text/Hex、Raw File、Auto TX、保留的 TX/RX 檢視及匯出 |
| Sequence Tab | Draft 編輯、Load/Save/Validate/Run、Transport 設定比對 |
| Last Run Panel | 已完成 Step、失敗、Partial Bytes 與 Transcript，明確匯出 Result |
| Notices | 操作結果或錯誤、原始 Backend 細節 |

操作者步驟與畫面請參閱 [Desktop 使用指南](USER_GUIDE.zh-TW.md)。

## 執行模式

| 模式 | UART | TCP |
| --- | --- | --- |
| Live（UI 初始模式） | 明確 COM 選擇及線路設定 | 明確 Host/Port 及 Timeouts |
| Simulation | 記憶體 Loopback、邏輯線路設定 | 記憶體 Loopback、僅 Timeout 設定 |

Desktop UI/IPC 使用 `live` 與 `simulation`（非 CLI 的 `simulate`）。Simulation 停用實體資源選擇；Desktop 沒有 periodic-rx-v1、Worker Streaming 或 Dry-run 執行模式。Sequence Validate 為獨立無 I/O 操作。Simulation 不解析 DNS／開啟 Socket 或設備連線。

## 連線設定

### UART／COM

| UI／DTO 欄位 | 預設 | 驗證 |
| --- | --- | --- |
| Port／`port` | 空 | Live 必選；Simulation Backend 替換為 "simulation" |
| Baud／`baud_rate` | 115200 | 十進位正整數，u32 上限 4294967295 |
| Data bits／`data_bits` | 8 | 5、6、7、8 |
| Parity／`parity` | none | none、odd、even |
| Stop bits／`stop_bits` | 1 | 1、2 |
| Flow control／`flow_control` | none | none、software、hardware |
| Timeout／`timeout_ms` | 1000 ms | 非負精確 JS 整數；Backend u64；0 依 Driver |

COM Refresh 探索埠但不開啟，可顯示 USB Metadata。數字編輯字串先驗證，不默默重寫無效輸入；Backend 再次驗證。

### TCP Client

| UI／DTO 欄位 | 預設 | 驗證 |
| --- | --- | --- |
| Host／`host` | 空 | Live 非空 Hostname/IP，不是 URL |
| Port／`port` | 空 | Live 正數 1–65535 |
| Connect Timeout／`connect_timeout_ms` | 3000 ms | 正 Safe Integer（JS），Backend u64 |
| I/O Timeout／`io_timeout_ms` | 1000 ms | 正 Safe Integer（JS），Backend u64 |

TCP 共用 Read/Write I/O Timeout 並獨立 Connect Timeout。Simulation 送出空 Host 及 Port 0，驗證 Timeouts，不解析 DNS。連線中與 Busy 期間設定鎖定，連線前選定。

## 基本操作流程

1. 選擇模式及 UART/COM 或 TCP。
2. 設定 Transport；Live 選擇明確授權的資源。
3. Connect；Native 呼叫成功建立目前 Session。新連線清除目前 Terminal View（失敗還原先前 History）。
4. 選擇 Terminal 或 Sequence；執行前驗證 Sequence Transport／Settings。
5. 查看 Notices、保留結果，需要時明確匯出。
6. 停止 Auto TX 或等待目前工作，再 Disconnect；關閉主視窗釋放 Session。

UI 於記憶體保存 Draft 與目前顯示狀態，無自動 Test History 持久化。

## 終端操作

| 輸入 | 行為 |
| --- | --- |
| Text | 精確 UTF-8，不自動加 CR/LF |
| Hex | 不分大小寫成對數字；略去 ASCII 空白 |
| Send | 非空 Payload；須已連線且無 TX Lock |
| Show TX | 過濾 Event 呈現，不改傳送或匯出位元組 |
| Clear View | 只清除 UI 保留的 History，不清硬體或 Session RX Buffer |

Tauri `send_serial` 轉換輸入，Core 執行 Write+Flush。無效輸入在送入執行前拒絕；Send 失敗可能有部分資料抵達設備，不可自動重送。

## 自動傳送

| 設定 | 意義 |
| --- | --- |
| Source input | 目前 Text/Hex Payload |
| Source file | 所選本機 Raw File 路徑，啟動時載入 Snapshot |
| Interval | 正整數毫秒，初始 1000 |
| Start/Stop | Core Periodic Runtime；第一筆立即，後續從 Send+Flush 完成後計算 |

傳送間持續 RX。Auto TX 期間 UI 鎖定互斥 TX/Sequence 按鈕，Core 獨立拒絕 Busy。Stop 結束後續排程，不立即中止已進行 I/O；不補發、無進度續傳或自動重送。

## 原始檔案傳送

手動 Send File 使用 Native 檔案選擇器與 `send_serial_file`。Backend 讀取整份非空檔案的 Raw Bytes，經相同 Core Runtime 傳送，不轉換行尾或 Hex。Auto TX File 啟動時同樣讀取一次整份檔案並重複該 Snapshot；空或不可讀檔案拒絕。Sequence `send_file` 不同：執行時分塊至多 4096 bytes，回報檔案數量，不將 Payload 放入 Transcript。不是 Worker HTTP 檔案上傳。

## 持續接收與顯示

| 顯示模式 | 範圍 |
| --- | --- |
| Event Hex | TX/RX 區塊，以大寫空白分隔 Hex |
| Event Text | RX UTF-8 文字跳脫控制字元；TX 仍為 Hex |
| Event Both | RX Hex 及文字；TX 仍為 Hex |
| Continuous Text | 僅 RX 串流；LF 換行、略去 CR、跳脫其他控制字元 |
| Continuous Hex | 非空 RX Event 間以單一分隔符串接位元組 |

Desktop RX Text 解碼在保留的 RX Event 間保存 Decoder State，非 CLI 每筆事件 Lossy 解碼。無效 UTF-8 可能呈現替代字元；Raw Bytes 為 authoritative。顯示事件邊界不保證設備 Frame。Terminal 僅於記憶體保存最新 5000 筆 TX/RX Event，匯出僅包括仍保留者。Sequence 期間 Continuous RX Monitor 不讀取，其邏輯結果獨立呈現。

## 序列編輯與執行

編輯器支援所有七種 Sequence v1 Step：`send_text`、`send_bytes`、`send_file`、`wait`、`read`、`read_until`、`repeat`（巢狀）。格式及驗證器由 Core 提供。

| 操作 | 行為 |
| --- | --- |
| New | 依目前所選 Transport Settings 建立尚無 Step 的 Draft |
| Load | Native 檔案對話框、Core 驗證並正規化 JSON 後更換 Draft |
| Save | 先驗證，再明確儲存正規化 v1 JSON |
| Validate | Core Parser；不連線、不執行 File Step 或 Sleep |
| Run | 已連線、無互斥 TX 且設定與 Transport 相符；由 Owner 執行 |

Draft 不存 COM Port、TCP Host/Port、Connect Timeout 或執行模式。UART 六欄位或 TCP I/O Timeout 須符合目前連線；不符停用 Run，Core 亦拒絕。New Draft 可空，儲存/執行的 Sequence 必須非空。執行中鎖定編輯器，不提供逐 Step Cancel、Resume 或隱藏重連。

目前 Last Run 保留已完成 Step 與邏輯 TX/RX Transcript，失敗時包含失敗 Step ID、Raw Diagnostic、可用 Partial RX 或檔案傳送進度。失敗 Step 不算完成，後續不執行。精確格式見 [Sequence Contract](../contracts/serial-sequence-contract.md)。

## 資料匯出

| 匯出 | 輸出 | 來源 |
| --- | --- | --- |
| Terminal Log | `.log` | Direction（TX/RX）+ 大寫空白分隔 Hex，每個保留 Event 一行 |
| Raw RX | `.bin` | 串接保留的 RX 位元組 |
| Raw TX + RX | `.bin` | 依 Event 順序保留 TX/RX 位元組，無 Direction Marker |
| Save Sequence | `.json` | 已驗證並正規化的 Sequence v1 |
| Save Result | `.json` | 目前 Desktop RunResult Pretty JSON 加最末換行 |

Native Save Dialog 選路徑，取消不寫檔。Terminal Export 與 Text/Hex 顯示及 Show TX 無關，只包含記憶體保留的 Event，非無限制實體擷取。Save Result 含 Desktop DTO 欄位，非 CLI 或 Worker Machine Schema。檔案內容/Log 可能敏感；不自動持久化或背景上傳。

## Runtime 與狀態管理

| 狀態／保護 | UI 與 Backend 行為 |
| --- | --- |
| disconnected／error | 不可 Active Send，能明確重新 Connect |
| connecting／disconnecting | 鎖定 Connection Settings 與互斥傳送控制 |
| connected | 無 Auto TX、Pending Send 或 Sequence 時可傳送 |
| running | 鎖定 Sequence Editor 及互斥 TX Settings |
| Auto TX 或 Pending TX | 限制互斥 Send/Run；Core 拒絕 Busy |
| Connection ID | 重連／失敗後忽略舊 Channel 事件 |
| Closing | Backend 拒絕新的 Connect/Send/Start/Run，協調 Disconnect |

Tauri `SessionManager` 包裝 Core `PersistentRuntime`，一個連線 Owner Thread 處理命令、週期 TX 及 RX。Monitor 在讀取前檢查緩衝位元組與 Transport Pending RX，空閒時短暫等待，且在下一次讀取前檢查命令。Sequence 在同一 Owner 暫時持有讀取權。非致命失敗恢復 Monitor，致命 I/O 結束連線。Busy 為獨立 Backend 保護而非排隊請求；UI 不縮短已設定 I/O Timeout。

## 中斷連線與資源清理

- Disconnect 使用 Core Owner Shutdown 並等待完成；阻塞 Write/Run 可能延後。TCP EOF 及致命 Read/Write/Flush 錯誤結束 Session 並回報；Timeout 本身不一定斷線。
- 主視窗 CloseRequested 防止提前關閉，只受理一次清理，以 Connect Gate 協調 Connect vs Close、Disconnect Session（已斷線算成功）、關閉開啟中的 Help 並 Exit；清理失敗會寫診斷，不保證設備成功終止。
- 僅關 Help 不影響通訊；不能因 Help 仍開著而讓主視窗 Auto TX 持續進行。
- 不送設備特定 Shutdown Bytes、不立即中斷阻塞操作、無自動重連、通用取消或背景 Run History。

## Tauri 命令參考

下列是 **Desktop 內部 IPC**，不是外部公開 HTTP API。前端參數省略 Tauri 隱含 App Handle 與 SessionManager State。Rust `Result<T, String>` 錯誤令 Invoke Reject；成功 `Result<(), String>` 無 Payload。

| Command | 前端參數 | 回傳／前置條件 |
| --- | --- | --- |
| `open_help` | `locale`、`theme` | 無；支援語言/主題 |
| `list_serial_ports` | 無 | Port DTO 陣列，不開啟設備 |
| `connect_serial` | `mode`、`settings`、`events` Channel | 無；已驗證 UART、單一連線 |
| `connect_tcp` | `mode`、`settings`、`events` Channel | 無；已驗證 TCP、單一連線 |
| `disconnect_serial` | 無 | 無；關閉任一 Transport |
| `send_serial` | `input`、`format` | 無；已連線／非 Busy，非空 Text/Hex |
| `start_periodic_serial` | `input`、`format`、`intervalMs` | 無；已連線／非 Busy、正毫秒 |
| `start_periodic_serial_file` | `path`、`intervalMs` | 無；檔案 Snapshot、已連線／非 Busy |
| `stop_periodic_serial` | 無 | 無；停止週期工作 |
| `send_serial_file` | `path` | 無；讀整份非空文件、已連線／非 Busy |
| `save_text_file` | `path`、`content` | 無；本機檔案寫入 |
| `save_binary_file` | `path`、`bytes` | 無；Raw Byte Array 寫入 |
| `load_sequence` | `path` | 正規化 JSON 字串；Core 驗證 |
| `save_sequence` | `path`、`json` | 無；Core 驗證後儲存 |
| `validate_sequence` | `json` | 無；無設備 I/O |
| `run_sequence` | `json` | RunResult；已連線、設定相符、非 Busy |

Connection Settings DTO Key 為 snake_case（見連線設定），頂層 `intervalMs` 則使用 Tauri 的 camelCase 參數映射。`mode` 為 live 或 simulation，`format` 為 text 或 hex。內部命令的 UI 路徑由 Native Dialog 選擇；讀寫本機檔案而非上傳。Tauri 把驗證與 Runtime Error 轉成原始診斷字串。Sequence 執行失敗可回傳含 Status failed 的結構化 RunResult，驗證／受理錯誤則 Reject Invoke。

## Channel、事件與結果

### Session Event

連線時提供 Tauri `Channel<Event>`，以 Discriminator `kind` 與 snake_case 值序列化。TypeScript 的 `SessionEvent` 對應：

| Rust Variant | `kind` | 其他序列化欄位 |
| --- | --- | --- |
| Connected | `connected` | 無 |
| Disconnected | `disconnected` | 無 |
| ConnectionError | `connection_error` | `message` 字串 |
| Data | `data` | `direction`（"tx" 或 "rx"）、`bytes` 整數 0–255 陣列 |

Desktop 區分操作回覆與 Event，忽略舊 Connection ID 的通知；Backend Event Callback 不讓 Frontend 取得 I/O 所有權。

### 結果 DTO

| DTO | 欄位 |
| --- | --- |
| PortDto | `port_name`、`kind`、`vid`、`pid`、`serial_number`、`manufacturer`、`product`（USB Metadata 可為 Null） |
| StepResultDto | `step_id`、`kind`、`bytes_written`、`file_name`、`file_bytes`、`requested_duration_ms`、`bytes`、`completed_iterations`（不適用細節為 Null） |
| TranscriptDto | `step_id`、`direction`、`bytes` |
| FailedFileDto | `file_name`、`file_bytes`（可 Null）、`bytes_written` |
| RunResult | `status`（success/failed）、`failing_step_id`、`error`、`partial_bytes`、`failed_file`（可 Null）、`step_results`、`transcript` |

Run 成功回傳 Status success；執行失敗回傳 Status failed 及已完成報告、可用診斷。檔案進度為確認 Flush 的位元組數，非遠端 ACK。DTO 使用 Byte Array 與 snake_case 欄位，並非 Worker Schema 3 或 CLI Schema 2 Hex 欄位。Desktop 無持久 Run ID/History。

## 語言與外觀

英文／繁體中文（`en`、`zh-TW`）字典僅影響呈現。有效 `serial-tool.locale` 保存值優先；初始語言辨識 zh-TW/zh-Hant，其他為 English。獨立 `serial-tool.theme` 支援 System/Light/Dark（System 跟隨 OS 偏好）。Storage 失敗不阻止使用。語言/主題切換不重連、清除保留 Transcript、改寫 Sequence JSON 或改變匯出位元組；Core/CLI/Worker 原始診斷及 Machine Payload 不翻譯。

## 離線說明

`open_help` 在獨立 Tauri 視窗開啟內建 `help/desktop.html` 或 `help/desktop.zh-TW.html`，以 System/Light/Dark Query 偏好呈現。同語言/主題重開聚焦已有 Help，不無謂 Reload；選擇不同語言/主題後開啟 Help 會導向相對 Asset。無須網路。關閉 Help 不影響連線。指南及 Help 產生各自維護，見 [Help 文件](../help/README.md)。

## 開發與建置

在 `apps/desktop` 執行：

| 工作 | 命令 |
| --- | --- |
| 安裝鎖定相依 | `npm ci` |
| Vite-only View | `npm run dev` |
| Tauri Desktop 開發 | `npm run tauri -- dev` |
| 前端測試 | `npm test` |
| 型別檢查 | `npm run typecheck` |
| 前端資產 | `npm run build` |
| 原生建置，不含 Installer | `npm run tauri -- build --no-bundle` |

Vite Build 輸出 `apps/desktop/dist/`，不是執行檔。Tauri 使用這些資產及獨立 Cargo Workspace；Windows Native Release 輸出 `apps/desktop/src-tauri/target/release/Serial Tool.exe`。Repository Windows Builder 使用 `npm run tauri build -- --no-bundle -- --locked`，複製兩個 EXE 至發行套件。

## 測試與驗證

遵循 [AGENTS.md](../../AGENTS.md) 與 [Testing Guidelines](../testing-guidelines.md)。相關 Desktop 修改時，從 `apps/desktop`：

```sh
npm ci
npm test
npm run typecheck
npm run build
```

Repository 根目錄（完成前端資產建置後）：

```sh
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

先跑受影響的聚焦測試。Rust/Tauri、前端、實際原生 GUI 與 Windows Release Acceptance 是不同證據。Vite-only Browser Render 或 Build 成功不代表原生操作已通過；實機驗證須另行授權。

## 安全與限制

- 僅一個已連線設備資源，UART 或 Raw TCP Client；無 TCP Server、設備協定解析、TLS 或自動重連。
- 無 Worker HTTP Server 或外部 IPC 合約；Tauri 命令服務應用程式前端。
- 無資料庫、永久 Job History、無限擷取、自動檔案保存或任意速率擷取保證；匯出 Raw Bytes 可能含敏感資料。
- 不具備逐步取消或立即中止正在執行的 I/O；Write/Flush 失敗不代表設備一定未收到資料。
- 使用 Simulation 安全查看操作，而非 Live 設備行為證據。

## 疑難排解

| 現象 | 檢查 |
| --- | --- |
| 無 WebView2／啟動錯誤 | Native Preflight；安裝系統 Runtime 後重啟，查看原始啟動錯誤 |
| UI 有畫面但控制失敗 | 使用 Tauri dev/Native Build，非 Vite-only Browser |
| COM 遺失／無法開啟 | Refresh Ports；Driver/設備、權限及其他程式占用 |
| TCP 拒絕連線或結束 | Host/Port、Connect 與 I/O Timeout；EOF 為斷線 |
| Connect 按鈕停用 | 有效數值、Live UART 選埠、Idle 狀態 |
| Send/Run 不可用 | 已連線、無 Auto TX 或 Active TX、Sequence 設定相符 |
| Text/Hex 不如預期 | 精確原始輸入與顯示模式；不自動加行尾 |
| 檔案 Send 或 Save 失敗 | 本機路徑、傳送檔可讀且非空、目的地權限 |
| Last Run 失敗 | 失敗 Step ID、Partial Bytes/File Progress 及原始錯誤 |
| Stop/Close 耗時 | 既有阻塞 I/O 或 Sequence 可能須完成；不能從 Close Request 推論清理通過 |

## 文件導覽

- [Desktop 使用指南](USER_GUIDE.zh-TW.md)
- [專案 README](../../README.zh-TW.md)
- [Core README](../core/README.zh-TW.md)
- [CLI README](../cli/README.zh-TW.md)
- [Serial Sequence Contract](../contracts/serial-sequence-contract.md)
- [Contracts](../contracts/)
- [Monorepo Layout](../architecture/monorepo-layout.md)
- [Testing Guidelines](../testing-guidelines.md)
