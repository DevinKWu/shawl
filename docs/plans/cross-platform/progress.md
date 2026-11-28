# 實作進度

## 2026-11-28 PR Review P2 本機修正

- LaunchAgent 以 GUI UID 的系統帳號資料查詢實際家目錄。註冊前比對 `HOME` 正規化後的路徑，若與帳號家目錄不符即拒絕。預設日誌和 LaunchAgents 目錄使用已確認的家目錄。直接使用鎖檔既有的 `libc` 0.2.159，依賴限於 macOS。
- launchd smoke 測試在 bootout 失敗後，只有 `launchctl print` 明確回報同一 job 不存在時才刪除本次 plist 與測試目錄，並保留 bootstrap 的原始退出碼。job 仍載入或查詢失敗時保留檔案供診斷。
- 新增 macOS 單元回歸測試 `launch_agent_home_rejects_another_directory`，涵蓋正確家目錄和不同的絕對目錄。新增 `bash tests/native-smoke-cleanup.sh` 模擬 job 不存在、仍載入或無法查詢。舊版在不存在情境留下 plist 和測試目錄（exit 1），修正後移除兩者並保留模擬 bootstrap 的 exit 5，另兩個情境均保留測試檔案。三個情境全部通過。
- `cargo fmt --all --check`、兩支 shell 腳本的 `bash -n` 及 `git diff --check` 通過。`aarch64-apple-darwin`、`x86_64-apple-darwin` 的 `cargo check --locked --all-targets --target <target>` 及嚴格 Clippy 交叉檢查均通過。Windows 原生 Check、嚴格 Clippy 及 `cargo test --locked --bin shawl -- --test-threads 1` 通過（91 通過、0 失敗、0 忽略）。
- 基準 HEAD 為 `5da22b9b87f4b21c84ceef16a18e5f71c65bdc27`，修正與回歸測試整理為單一本機提交。macOS 新單元測試的實際執行及 LaunchAgent／LaunchDaemon 原生驗收等有 Mac 再做。未推送、觸發 CI 或變更 PR。

## 2026-11-28 macOS 原生驗收與整體 PR Review

### macOS 原生驗收

- 驗收目標為 `feature/cross-platform` 的 `5da22b9b87f4b21c84ceef16a18e5f71c65bdc27`。本機為 Windows，現有 SSH 設定與可用工作環境未提供可確認的 macOS 主機，使用者已確認目前沒有 Mac。
- 原生 Rust 工具鏈、Mach-O 建置、`plutil` 語法驗證及 LaunchAgent、LaunchDaemon 的啟停、信號、重啟、日誌和清理皆待實測。macOS 測試未執行，因此無原生測試計數。本輪未建立或載入任何 launchd 服務。
- 下一輪需在可用的 Mac 上記錄 `sw_vers`、`uname -m`、`rustc -vV` 及 `cargo -V`。用相同 SHA 執行原生格式、Check、嚴格 Clippy、build、完整 `cargo test --locked -- --test-threads 1` 與 `cargo test --locked --bin shawl -- --ignored`。在有 GUI 登入的普通帳號與可授權的 sudo 下，分別跑 `tests/native-smoke.sh user` 與 `system`，補測預設退出策略、登入／開機載入與殘留程序。

### 整體 PR Review

- 完成 `develop`（`b409acebe931c4cc2e6091f254cbaee912d0d637`）至功能分支 HEAD 的本機 Review，涵蓋三平台分派、CLI、服務定義、註冊和清理、依賴、測試、工作流程與文件。PR 仍是開放草稿，遠端 API 回報 0 筆 Actions 執行。
- **P2 LaunchAgent 可能寫到 GUI 帳號不會載入的路徑。** 若 `HOME` 被啟動環境指定到另一個絕對目錄，`add` 仍檢查實際 UID 的 GUI domain，卻向替代路徑寫檔並宣稱下次登入會載入。也會漏查該帳號真正家目錄的未載入同名 plist。應以帳號實際家目錄決定安裝路徑，或拒絕不符的 `HOME`。此為原始碼檢查，待在 Mac 複驗。 [macos.rs](../../../src/macos.rs#L193-L205) [Apple launchd 指南](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html)
- **P2 bootstrap 失敗時可能留下帶 `RunAtLoad` 的測試 plist。** smoke 腳本只記錄 plist 已註冊。若 bootstrap 在載入前失敗，cleanup 對不存在的 job 執行 bootout，遇非零結果即退出，保留 plist 與 fixture。Windows Git Bash 以假的 `launchctl` 重現這條控制流程，腳本 exit 1，兩者仍在，隨後刪除本次模擬目錄。應區分已確認 job 不存在與無法確認停止，前者移除本次 plist 與 fixture。 [native-smoke.sh](../../../tests/native-smoke.sh#L73-L85)
- `bash -n tests/native-smoke.sh`、PR diff 與工作樹的 `git diff --check` 均通過。Linux 原生驗收使用的 `029d0ef` 至目前 HEAD 只有文件差異。Windows 原生紀錄為同一 HEAD，111 通過、0 失敗、0 忽略。
- 整體 PR 尚未達合併驗收標準。先處理 Review 發現的兩項問題，再以可用 Mac 驗證 launchd，最後複查修正後的 PR。此次只更新本機進度，未提交遠端 Review、推送、觸發 CI、將 PR 轉為 Ready 或合併。

## 2026-11-28 Windows 11 Home 原生驗收

- Windows 原生驗收通過。基準為 `feature/cross-platform` 的 `5da22b9b87f4b21c84ceef16a18e5f71c65bdc27`，與遠端分支和 [PR #1](https://github.com/DevinKWu/shawl/pull/1) HEAD 一致。PR 為指向 `develop` 的開放草稿。
- 環境為 Windows 11 Home 26H2 x64（26300.9974，`zh-TW`）、PowerShell 7.6.9、Rust `1.99.1 (58cf8f9c3 2026-10-13)`、Cargo `1.99.1 (5f94df478 2026-08-27)`。Rust host 為 `x86_64-pc-windows-msvc`。執行 `rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc` 後兩個 target 皆已安裝。
- 初次 Check、Clippy 和建置因找不到 `link.exe` 結束（exit 101）。使用者確認 UAC 後，以 Microsoft 簽章有效的安裝程式執行 `--passive --norestart --wait` 並成功安裝（exit 0）。Visual Studio Build Tools 為 `18.12.12412.261`，MSVC 工具組為 `14.52.37025`，兩架構的 `link.exe` 均為 `14.52.37029.0`。確認 Windows SDK `10.0.26100.0` 的 x64/x86 程式庫及 `rc.exe` 可用。
- 安裝後執行 `cargo fmt --all --check`、`cargo check --locked --all-targets`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo build --locked`、`cargo build --locked --release --target x86_64-pc-windows-msvc` 和 `cargo build --locked --release --target i686-pc-windows-msvc`，全部 exit 0。既有 `speculate` 相依的 `syn` 0.14.9 未來相容性警告可另開 Issue 追蹤升級。
- Release `shawl.exe` 的 PE 架構為 x64 `0x8664` 和 x86 `0x014C`。兩版的 `--version` 均顯示 `shawl 1.9.0`，`--help`、`add --help`、`run --help` 皆 exit 0，無效子命令皆 exit 2。
- 在受保護的 `C:\ProgramData\ShawlAcceptance-6b0aab26` 執行原始碼快照，目錄及測試執行檔擁有者為 Administrators，只有 Administrators 與 SYSTEM 可寫入，Users 僅可讀取與執行。執行前以 `sc.exe query` 及程序查詢確認固定服務名稱和測試程序無衝突。使用者確認 UAC 後，執行 `cargo test --locked -- --test-threads 1`，exit 0，共 111 通過（91 單元、20 SCM 整合）、0 失敗、0 忽略。現行 `zh-TW` 系統上的 SCM 欄位與既有斷言相容。
- SCM 測試涵蓋服務註冊、查詢、啟停與刪除、正常及服務特定退出碼、Ctrl+C、正常停止、工作目錄、環境變數、PATH、引數和日誌選項。獨立補測確認重複註冊回傳 exit 1 且 SCM 設定未變，以及 `cmd.exe /D /C cd` 印出含空格的實際 `--cwd`。
- 異常重啟補測中，子程序兩次以代碼 7 結束。Shawl 等待 5000 ms 後重啟一次，收到 SCM 停止後記錄 `Cancelling before launch`，再等待 5500 ms 仍只有兩次啟動。逾時案例中，PID 38976 忽略 Ctrl+C，Shawl 記錄逾時強制終止，並確認指定執行檔的該 PID 已退出。
- Job Object 補測依 SCM 服務 PID 40744、父子 PID 關係及執行檔路徑確認子程序 25904 和孫程序 26044。Shawl 日誌記錄加入 Job Object，SCM 停止後兩者均已退出。另用 `sc.exe config <測試服務> start= auto` 設定，`sc.exe qc` 確認 `START_TYPE 2 AUTO_START`，隨即還原 demand。依使用者要求，未重開機，未實測重新開機後的啟動。
- 首次補測在讀取使用中的日誌時遇到 Windows 檔案共享限制。該輪服務全部清理後，改用允許共享讀寫的唯讀控制代碼重跑補測，全部通過。Shawl 程式碼、測試及斷言均無修改。
- 最後逐一查詢 `shawl`、`shawl_tree` 及兩輪補測的 6 個專屬名稱，`sc.exe query` 全部回報 1060。未發現 `shawl-child.exe`、`shawl-child-copy.exe` 或受保護目錄中的測試程序。測試副本、執行檔、暫存 Cargo 快取及下載的安裝啟動程式皆已清理。完整測試與補測證據分別保留在上述受保護目錄的 `scm-transcript.txt`、`scm-supplement.txt`。
- 下一步是完成 macOS 原生驗收及整體 PR Review。若之後需要確認 Windows 重新開機後的實際啟動，另行取得重新開機同意。PR 維持草稿。

## 2026-11-26 Review 與驗證

- 接手時遠端 `develop` 為 `b409aceb`，功能分支為 `a3ee9cc`，領先 17 個提交且落後 0 個。已以功能分支建立指向 `develop` 的 [草稿 PR #1](https://github.com/DevinKWu/shawl/pull/1)。
- Rust stable 1.100.0 上，`029d0ef` 通過 Linux 的 `cargo fmt --all --check`、`cargo check --locked --all-targets`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`（58 個）和 `cargo build --locked`。另以 systemd 257 執行 Rust 產出之 user unit 語法測試（1 個），以及 `actionlint`、`bash -n tests/native-smoke.sh` 和 `git diff --check`。
- macOS `aarch64-apple-darwin`、Windows `x86_64-pc-windows-gnu` 和 `i686-pc-windows-gnu` 均通過 `cargo check` 與嚴格 Clippy（含測試目標）。macOS 的 3 個純 Rust plist 測試亦在 Linux 隔離測試專案通過。Windows SCM、Job Object 原生回歸及 macOS `plutil`、launchd 原生測試仍待執行。
- RustSec 稽核確認 `crossbeam-epoch` 0.9.18 命中 [RUSTSEC-2026-0204](https://rustsec.org/advisories/RUSTSEC-2026-0204)，鎖定至 0.9.20 後重跑，未發現已知漏洞。現有 `chrono` 有停止維護警告，`speculate` 的 `syn` 0.14.9 有 Rust 未來相容性警告。
- 獨立 Debian 13 VM（systemd 257.13）使用 `029d0ef` 通過 system 與 user scope 的 `tests/native-smoke.sh`。驗證包括特殊路徑、完整 argv/env/cwd、非 root UID、檔案權限、重複拒絕、異常重啟、停止、journal 和子程序清理。另確認 user scope 的載入路徑錯配及有效 `Type` 不符皆會拒絕並移除註冊檔。
- Debian VM 已驗證 system scope 與啟用 lingering 的 user scope，在 `systemctl enable` 後於新 boot ID 下各自啟動一次，且服務 UID 正確。
- 功能分支推送及開啟 PR 後，GitHub API 仍回報 0 個 Actions 工作流程、0 筆執行。啟用 Main 工作流程回傳 404，查詢及啟用儲存庫 Actions 設定均回傳 403（`Resource not accessible by integration`）。需要儲存庫管理者啟用 Actions 後，確認三平台的原生執行結果。PR 維持草稿。

## 接手前紀錄

### 已完成（當時尚未編譯驗證）
- 分支建立，實作開始時確認未落後 develop；保留原有 Windows 服務實作。
- Windows 相依及 build resource 分離，既有 CLI 平台分派。
- Linux systemd user/system 服務定義產生、註冊、載入檔案驗證與失敗清理。
- macOS launchd gui/system plist 產生、註冊、plutil 驗證；原生管理指令由管理者操作。
- Unix 系統級註冊須指定非 root 服務帳號，共用安全檔案建立與名稱驗證。
- 新增單元測試（scope、CLI 帳號參數互相依賴、引數/XML escaping、環境變數、重複檔案防護與重啟策略），更新平台文件與三平台 CI test matrix。
- 新增原生設定語法測試（systemd-analyze/plutil 驗證 Rust 實際產出的檔案），CI 在 Linux/macOS 明確執行；不註冊或啟動服務。

- Review 修正：原子發布服務檔案且不覆寫檔案/符號連結、macOS 先 lint 再發布並檢查標準目錄未載入 label、systemd system scope 清除繼承環境並確認實際 User 屬性；補齊相應測試。

- 新增 tests/native-smoke.sh，供 Linux/macOS user/system scope 驗收；既有 hosted CI 測試矩陣新增 system scope smoke，不新增 workflow 或工作。

### 當時的驗證與限制
- 本次容器確實無 cargo/rustc；未編譯或執行 Rust 測試。本次本地 systemd 257 對代表性系統級 unit 執行 verify，exit 0（測試用 nobody 帳號有安全警告）；並非 Rust 產出或原生整合驗證。新加入的語法測試尚未執行。
- 本輪 HEAD 56a308548154937689af239f410ea5057122fb99 的 Actions 執行數為 0；容器再次確認無 cargo/rustc，且無法解析 GitHub 與 Rust 下載站 DNS。尚無三平台測試成功證據。
- 本輪代表性 user unit 以本機 systemd 257 verify 返回 0；代表性 plist 以 Linux 上的 Swift plutil -lint 返回 0，Python plistlib 反序列化保留特殊字元及空引數。並非 Rust 產出、macOS 原生驗收或服務生命週期測試。
- macOS 系統級服務初版需要 --no-log 或 --no-log-cmd；使用者日誌無內建輪替；兩平台無法等價映射的選項明確拒絕。非標準目錄未載入的 launchd plist 不在衝突檢查範圍。
- Windows 原有 SCM/Job Object 程式碼未修改，但回歸測試仍須執行。

- smoke 腳本已本機執行 bash -n、無參數拒絕（exit 2）與獨立 fixture 的 argv/env/cwd/UID、SIGTERM 測試（exit 0）；並非原生服務註冊測試。尚未執行完整 smoke 或 CI。

### 接手前的待辦
- 確認 GitHub Fork Actions 啟用狀態與三平台 CI 結果，修正實際編譯、格式及測試問題。
- Linux/macOS 原生 user/system 實機整合驗收：參數保真、服務帳號、重複註冊、重啟、停機、日誌、開機/登入載入與失敗清理。
- 補齊確有必要的原生差異處理，不新增 TOML/.env/mise 或統一 CRUD CLI。
