# herdr-diff-reviewer TODO

Fork 自 [persiyanov/herdr-reviewr](https://github.com/persiyanov/herdr-reviewr) v0.52.2（commit `bb71050`）。
優先順序：P0 必須先做，P1 是主要差異化，P2 之後再說。

## P0：上架前要先處理

- [ ] **建立 GitHub repo 並推上去**：`git remote add origin https://github.com/tingggggg/herdr-diff-reviewer.git && git push -u origin main`。
  舊的 GitHub fork 用了同一個名稱，要先刪掉或改名。
- [ ] **裝 Rust 1.99.1 並跑 `just ci`**，確認改名沒有弄壞測試（改名後還沒編譯過）。
- [ ] **內部命名空間和原版分開**。目前和 reviewr 共用以下名稱，兩個外掛在同一個 repo 裡會互相干擾：
  - git 私有 ref `refs/worktree/reviewr/`（`src/git.rs` 的 `BASE_PICK_REF`、`TURN_BASE_REF`，以及 `src/watch.rs`）
  - 私有 index 目錄 `<git dir>/reviewr/`（`src/git.rs:1824`）
  - pane 標籤 `LABEL = "reviewr"`、socket request id `reviewr:send`（`src/herdr.rs`）
  - 訊息前綴 `reviewr:`（`src/actions.rs`、`herdr/install.sh` 的 `SAY`）
  這些在測試裡大量出現（`tests/`），要一起改。
- [ ] **發第一個 release v0.1.0**：`.github/workflows/release.yml` 會依 tag 建 binary，`herdr/install.sh` 依 manifest version 下載。
- [ ] **加 GitHub topic `herdr-plugin`**，確認 manifest 能通過市集的檢查。
- [ ] README 的功能列表、截圖和 demo（`assets/demo.tape`）改成新外掛的內容。

## P1-1：遞迴多 repo 審查（第一優先功能）

目標：在一個不是 git repo 的上層資料夾開啟，同時審查底下所有子資料夾，包含沒有 `.git` 的資料夾。

```
folderA/                (無 .git)
  subfolderA1/          (無 .git) ← 新增的 implement.md 也要顯示成新增檔案
  subfolderA2/          (.git)
  subfolderA3/          (.git)
folderB/                (無 .git)
  subfolderB1/          (.git)
  subfolderB2/          (無 .git)
```

**現況限制**
- `src/actions.rs:451` 的 `review_dir`：候選資料夾都不在 git worktree 時，直接拒絕開 pane（"no repo to review … not a git repo"）。
- `src/lib.rs` 的 `repo_root` 和 `App::new(repo, …)`：一個 pane 只對應一個 repo。watcher、world worker、git session、turn tracking 都綁在 `app.repo` 上。

**設計**
- [ ] **探索（discovery）**：從根目錄往下找，深度可設定，略過 `node_modules`、`target`、`.venv` 等。每個子資料夾分成兩種單位（unit）：
  - **git unit**：有自己 `.git`（目錄或檔案，含 worktree 和 submodule）的資料夾。
  - **plain unit**：沒有 `.git`、也不在任何 git unit 裡的資料夾或檔案（例如 A1、B2，以及 folderA 根目錄本身的散落檔案）。
  - 巢狀規則：git unit 裡面的東西歸那個 repo 管；plain unit 不能把底下的 git repo 也算進去。
- [ ] **plain unit 的 diff：影子 repo（shadow repo）基準**
  - 在 `$HERDR_PLUGIN_STATE_DIR/shadow/<路徑 hash>/` 建一個私有 git 目錄，用 `git --git-dir=<shadow> --work-tree=<folder>` 做 `add -A` 加 `write-tree` 拍快照，跟現在 turn snapshot 的作法一樣。
  - **不寫入使用者資料夾**，符合原本的 **No writes** 原則。
  - 基準時間點：開啟 pane 時、agent 每輪開始時（沿用 `src/turn.rs`），或使用者手動「標記為已審」。
  - 拍快照後才新增的檔案（例如 `implement.md`）會顯示成 added。
  - 排除規則：可設定的 exclude，加上檔案大小上限，避免掃到大型產出物。
- [ ] **介面**
  - 檔案列表依 unit 分組，例如 `subfolderA2 ▸ src/foo.rs`，可以收合；每組顯示變更數量。
  - 用一個鍵在各 unit 之間跳轉。
  - 範圍（scope）依 unit 各自計算：git unit 照原本的四種；plain unit 只有「自基準以來」和「上一輪」。
  - 「All files」分頁和搜尋涵蓋所有 unit。
- [ ] **送出註解**：路徑寫成相對於根目錄（例如 `folderA/subfolderA2/src/foo.rs:12`），agent 不論 cwd 在哪都看得懂。
- [ ] **設定**：`roots`、`discover_depth`、`exclude`、`plain_folders = "snapshot" | "ignore"`、`max_units`。
- [ ] **watcher**：一個根目錄用一個遞迴 watch，再依路徑分派給各 unit；git 檔案的變更只送給所屬的 repo。

**實作順序**
1. [ ] `review_dir` 允許非 git 根目錄（需開啟多 repo 模式），先開出 pane。
2. [ ] 先做「unit 選擇器」：在非 git 根目錄開啟時，列出所有 unit，選一個進入審查。可以沿用現有的 `W` 切 worktree 機制（`switched_app`）。成本低，也能立刻解決不在 git 裡開不起來的問題。
3. [ ] 實作 plain unit 的影子 repo 基準，讓 A1、B2 能單獨審查。
4. [ ] 聚合檢視：`App` 從單一 `repo` 改成管理多個 unit（每個 unit 各有自己的 world 和 git session），檔案列表分組。這一步重構最大。
5. [ ] turn tracking 涵蓋所有 unit：agent 每輪開始時替每個 unit 拍快照。
6. [ ] 效能：unit 很多時，背景刷新改成只處理有變動的 unit；先用 `scripts/bench_tui.py` 量基準。

## P1-2：補上其他外掛有、reviewr 沒有的功能

- [ ] **註解存檔**：依根目錄存成 jsonl，關掉 pane 也不會遺失，送出後封存、可還原（review-annotate 和 annotate 都有）。
  注意：上游 AGENTS.md 的 **Comments survive** 原則寫明「comment store is in-memory by design — do not propose persisting it」。做這項要一併改寫這條原則。
- [ ] **雙向討論串**：agent 可以用 CLI 回覆或標記已解決（參考 review-annotate 的 `herdr-review comment reply|resolve`），並附一份 agent skill。
- [ ] **送出方式可選**：除了現在的「只貼上」，加上「直接送出」（`herdr agent prompt`）和「複製成 Markdown」。
- [ ] **審 agent 的回覆**：讀 Claude Code、Codex 的對話紀錄，對最後一則回覆下註解（不需要 git）。
- [ ] **標記檔案已審**（上游 roadmap 也有，先看上游會不會做）。
- [ ] **註解類型**：looks good、要修改、問題、修改建議。

## P2：之後再考慮

- [ ] 審 Markdown 或規格文件時的「核准」流程（參考 annotate 的 gate）。
- [ ] 匯出整份審查紀錄（JSON、Markdown）。
- [ ] 跨 repo 的 PR 檢視：每個 git unit 各自的 PR 狀態。

## 跟上游同步

- 上游 remote 名稱是 `upstream`：`git fetch upstream && git merge upstream/main`。
- 新功能盡量放在新模組（例如 `src/units.rs`、`src/shadow.rs`），少改原本的檔案，減少合併衝突。
- 通用的修正 PR 回上游，不要只留在這裡。
