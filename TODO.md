# herdr-diff-reviewer TODO

Fork 自 [persiyanov/herdr-reviewr](https://github.com/persiyanov/herdr-reviewr) v0.52.2。
這裡只列大方向，細節在實作時再拆。

## 1. 遞迴多 repo 審查

在一個不是 git repo 的上層資料夾開啟，一次審查底下所有子資料夾，包括沒有 `.git` 的。

```
folderA/
  subfolderA1/   (無 .git) ← 新增的 implement.md 等檔案也要能審 diff
  subfolderA2/   (.git)
  subfolderA3/   (.git)
folderB/
  subfolderB1/   (.git)
  subfolderB2/   (無 .git)
```

- [x] **MVP**（`src/units.rs`）：在非 git 資料夾也能開啟；往下探索子資料夾，有 `.git` 的當 repo，
  沒有的當一般資料夾；外掛狀態目錄裡的影子 repo 當基準，不寫入使用者資料夾。
- [x] 所有資料夾合在同一個檔案樹、依資料夾分組，不用切換；註解路徑相對於根目錄。
- [x] 拍快照與重拍（「標記為已審」）：herdr action `snapshot` 不用開 pane；pane 裡按 `M` `M`。
- [ ] repo 裡只有 commit、沒有改檔時，pane 要自動更新（目前要按 `r`）。
- [ ] 「上一輪」範圍也追蹤 cwd 在子資料夾的 agent。

## 2. 審查紀錄保存，並和 agent 雙向討論

- 註解存檔，關掉 pane 不會遺失；送出後封存，可以還原。
- 每則註解是一個討論串，agent 可以回覆或標記已解決（參考 review-annotate）。
- 送出方式可選：只貼上、直接送出、複製成 Markdown。
- 注意：上游 AGENTS.md 的 **Comments survive** 原則規定註解只放記憶體，要先改寫這條。

## 3. 不只審 diff：審 agent 回覆、計畫和文件

- 對 agent 的最後一則回覆、計畫或規格文件逐段下註解，不需要 git（參考 annotate）。
- 核准關卡：審完計畫按「核准」，agent 才開始實作。

## 4. 審查結論可重用，避免重工

- 把每次審查的結論和決定匯出成 agent 能查的紀錄（CLI 或 MCP）。
- 新 session 開始時先查相關的審查結論，不用重新讀舊 diff 和對話，省時間和 token。

## 上架準備

- [x] 建立獨立 GitHub repo、改外掛 id
- [x] 內部命名空間（git ref、`.git` 目錄、pane 標籤、訊息前綴）和原版分開
- [x] 發 v1.0.0 release（上游已用過 v0.1.0）
- [x] README 換上新的 demo GIF（`python3 assets/demo.py`）
- [ ] 加 `herdr-plugin` topic

## 跟上游同步

`git fetch upstream && git merge upstream/main`。新功能盡量放在新模組，少改原本的檔案。
