# kuai-terminal 終端機乖乖

[English](README.md) · [發行流程](docs/RELEASE.md)

在台灣，有些人會在機房放一包綠色乖乖，希望機器乖乖運作。輸入 `kuai`，讓乖乖在終端機裡轉一圈。按任意鍵就能結束。

![旋轉動畫預覽](docs/media/rotation.gif)

**4.0.0** 支援 Windows、Linux 的 x64 和 ARM64，以及 Intel 和 Apple Silicon Mac。請到 [GitHub Releases](https://github.com/shanewu0907/kuai-terminal/releases) 下載套件與 SHA256SUMS。

## 4.0 新功能

原始碼可在專案根目錄用 `cargo install --locked --path crates/kuai-terminal` 安裝成 `kuai`。[其他平台的封裝說明](docs/packaging.md)

| 指令 | 用途 |
| --- | --- |
| `kuai -b lucky` | 每次啟動抽一次，80% 原版綠色，其他九色均分 20%。`random` 保留隨機 RGB。 |
| `kuai -G` | 支援 SIXEL 時顯示高畫質 GIF，其他終端退回字元模式。 |
| `kuai -8 -a spin,reverse,bounce,shake -s 2 -l 1` | 依序播放四種效果，每種兩秒。另有 pingpong 來回、direction 隨機方向、fade 淡入淡出和 random 隨機效果。 |
| `kuai -b rainbow -a pingpong -e` | 炫彩來回旋轉，使用省資源模式。 |
| `kuai -i -F os,cpu,ram,disk,colors -D below -A cyan` | 指定資訊順序、排版和配色。預設不收集。 |
| `kuai cfg` | 用方向鍵和 Enter 選擇，Esc 返回，選「儲存」才套用。文字問答用 `cfg --text`。 |
| `kuai -L zh-TW -w` | 儲存繁體中文。英文用 `-L en -w`。 |
| `kuai th c cat.png --remove-bg --resize 220x250` | 建立主題。可加 `--crop X,Y,W,H`。PNG、GIF 可直接用，MP4 和 WebM 需支援 fd 輸入的 FFmpeg。 |
| `kuai th p cat` | 預覽。用 `th s cat` 選用、`th e cat cat.zip` 匯出、`th i cat.zip` 匯入、`th r` 還原。 |
| `kuai dr` | 診斷安裝位置、終端與設定。 |

獨立安裝可用 `kuai up --check`、`up --beta`、`up --version VERSION`、`up --rollback` 和 `un`。套件管理器安裝的版本交由原管理器處理。可攜版不會自行替換。
預設手動更新。可用 `-U notify -w` 每日通知或 `-U download -w` 預先下載，安裝前仍需確認。登入動畫和 SSH 都不自動檢查。

## 快速安裝

**Windows** 請下載 [x64 ZIP](https://github.com/shanewu0907/kuai-terminal/releases/download/v4.0.0/kuai-terminal-4.0.0-windows-x86_64.zip) 或 [ARM64 ZIP](https://github.com/shanewu0907/kuai-terminal/releases/download/v4.0.0/kuai-terminal-4.0.0-windows-arm64.zip)，解壓縮後在該資料夾用 PowerShell 執行 `.\kuai.exe`，也可以用 [PowerShell 安裝腳本](docs/packaging.md)。

APT 需另外簽章，版本可能比 GitHub Releases 晚上架。**Ubuntu 或 Debian**（amd64、arm64）使用下方指令即可加入專案的簽章 APT 來源並安裝。需要 curl 和管理員權限，可先[檢視腳本](https://github.com/shanewu0907/apt/blob/main/install.sh)。

~~~sh
curl -fsSL https://shanewu0907.github.io/apt/install.sh | sh
kuai
~~~

之後執行 `sudo apt update && sudo apt upgrade` 就會一起更新。只想安裝或更新乖乖，可用 `sudo apt update && sudo apt install kuai`。如果執行到舊版，先用 `type -a kuai` 查看路徑，再用 `/usr/bin/kuai migrate --check` 檢查遷移計畫。

**macOS 或不使用 APT 的 Linux** 可用[獨立安裝腳本](install.sh)。腳本會核對發行檔的 SHA-256，安裝到 `~/.local/bin/kuai`，不需要 sudo。

~~~sh
curl -fsSL https://raw.githubusercontent.com/shanewu0907/kuai-terminal/main/install.sh | sh
~~~

腳本預設保留既有的個人安裝。請先閱讀下方遷移步驟，確認要升級後再把指令末尾的 `sh` 換成 `sh -s -- --upgrade`。

## 原始碼與手動安裝

已安裝 Rust stable 的使用者可在原始碼根目錄試跑。

```sh
cargo run --release --locked --bin kuai -- -g quadrant -c truecolor
```

Linux 和 macOS 手動安裝請核對下載檔與 `SHA256SUMS`，解壓縮後在資料夾內執行 `sh install.sh`。程式會放到 `~/.local/bin/kuai`，請確認這個目錄在 PATH 中。

若已有 `~/.local/bin/kuai`，請用解壓縮後的新版執行檔檢查遷移計畫，確認輸出的路徑與雜湊後再執行第二行。

```sh
./kuai migrate --check -p bash
./kuai migrate -p bash
```

遷移保留 pipx 環境和原設定，只替換所選 shell 已存在的標記區塊。備份放在 `~/.local/bin/.kuai-migration`。執行 `kuai mg -u -p bash` 可復原舊指令和啟動區塊。若之後手動修改過相關檔案，程式會中止回復。使用 Zsh 請改為 `-p zsh`。若改用 Debian 套件，請從 `/usr/bin/kuai migrate` 遷移舊的使用者指令，讓連結跟隨系統套件更新。

## 換色與播放

### 圖片模式

```sh
kuai -G                  # 內嵌 GIF，最高 320×378
kuai -G -b rainbow -e    # 彩虹漸變與省電模式
kuai -8                  # 原版終端字元動畫
kuai conf s display gif  # 儲存偏好，改回用 kuai conf s display 8bit
```

`-G / --gif` 透過 SIXEL 顯示 100 幀的 GIF，終端沒有回報支援時會改用原本的字元模式。`-8 / --8bit` 是原版字元畫面，顏色仍可選 truecolor、256 或 mono。透過 SSH 時由本機終端決定能否顯示圖片。VS Code 需開啟 `terminal.integrated.enableImages`，GPU 加速設為 auto 或 on。部分 Linux 主控台與 Ubuntu 終端只支援字元模式。建議至少 41 欄、25 列。圖片模式會增加傳輸量，慢速連線可加 `-e`。

GIF 已去背。VS Code 啟用終端圖片後，請新增終端機再重新 SSH 連線。若無法顯示圖片，可用 `-8` 切回字元動畫。

4.0 的 `-b` 新增 blue、purple、pink、orange、white、black、六位 HEX 與十進位 RGB。只替換綠色包裝區域，可搭配 `-c truecolor`。

```sh
kuai -b rainbow -s 4 -l 2   # 彩虹漸變，四秒一圈，共兩圈
kuai -b breathing           # 綠色呼吸燈
kuai -b cycle               # 整包同步變色
kuai -b random              # 每次啟動隨機選一次
kuai -b '#FF69B4'           # 粉紅色 HEX
kuai -b 255,105,180         # 等價 RGB
```

動態效果每圈重複一次。靜態模式取正面第一幀。用 `kuai conf s tint rainbow` 設定預設效果，`kuai conf r tint` 恢復原版綠色。3.2 無法讀取新增色彩設定，降版前請先匯出設定。

![由 Rust 實際輸出的綠、黃、紅、灰四種包裝](docs/media/colors.png)

```sh
kuai -b green -s 3 -l 2
kuai -b yellow -S
kuai -b red -c truecolor -g quadrant
kuai -b gray --save
```

`-b` 選包裝色，`-c` 選終端機色彩模式。上圖是素材正面預覽，實際字形、色彩取決於字型和終端機。`mono` 只顯示明暗。

## SSH 登入

```sh
kuai conf s scope ssh
kuai conf s playback once
kuai in -p bash
```

安裝指令不會自動修改登入檔。手動加入區塊後，`scope` 可選 `all`（預設，所有互動終端機）、`ssh`、`manual`。`playback` 預設 `once`，保留最近最多 256 筆 SSH 連線與終端識別資訊的雜湊。相同識別資訊若被重用，舊紀錄被淘汰前可能略過播放。預設會略過 tmux、screen 和非互動式 SSH。

```sh
kuai conf s playback cooldown
kuai conf s cooldown 600
kuai rm -p bash
```

`cooldown` 計時由同一使用者的終端機共用。`always` 允許重複播放。手動執行 `kuai` 不受冷卻限制。播放不需連網，結束後沒有常駐程序。

## 指令速查

| 簡寫 | 完整指令 | 功能 |
|---|---|---|
| cfg | configure | 互動設定 |
| in / rm | install-hook / uninstall-hook | 加入或移除啟動區塊 |
| -p | --shell | bash、zsh |
| -b / -c | --tint / --color | 包裝色、終端色彩模式 |
| -g | --glyph | auto、half、quadrant、sextant |
| -s / -l | --seconds-per-turn / --loops | 每圈 0.1–3600 秒，0–1000000 圈，0 圈代表無限循環 |
| -H / -m | --height / --size-mode | 高度 auto 或 2–500 列，尺寸 auto 或 fixed |
| -i / -I | --info / --no-info | 顯示或隱藏系統資訊，預設關閉 |
| -k / -C | --keep / --clear | 結束時保留或清除圖案 |
| -S | --static | 靜止正面圖 |
| -L | --lang | auto、zh-TW、zh-CN、en、ja、ko |
| -w | --save | 將本次選項存為預設值 |
| -P / -e | --performance / --eco | 效能模式或省電模式 |
| -f / -u / -M | --fps / --max-cpu / --max-memory | 1–30 FPS、單核心目標 1–100%、快取 16–4096 MiB |
| -B | --benchmark | 離線測量並輸出 JSON |
| -h / -v | --help / --version | 說明、版本 |
| mg | migrate | 檢查 -n 或 --check，回復 -u 或 --undo |
| conf | config | get/g、set/s、list/l、reset/r、import/i、export/e |
| ps | preset | save/s、load/o、list/l、delete/d |

```sh
kuai -L zh-TW -h
kuai -b red -s 2 -w
kuai conf l
kuai conf g tint
kuai conf s info false
kuai conf s color 256
kuai conf r height
kuai conf e settings.json
kuai conf i settings.json
kuai ps s work
kuai ps l
kuai ps o work
kuai ps d work
```

`kuai conf r` 重設全部設定。預設組名稱限 1–64 個英數字、底線或連字號，載入時會取代目前設定。匯出請使用新檔名。設定在 `~/.config/kuai-terminal/config.json`，若指定絕對路徑的 `XDG_CONFIG_HOME` 就以它取代 `~/.config`。語言依序採用 `-L`、`KUAI_LANG`、儲存的語言、系統語系，找不到對應時用英文。

## 資源與測試

| 模式 | FPS 上限 | 單核心目標 | 快取預算 |
|---|---:|---:|---:|
| auto | 30 | 10% | 32 MiB |
| eco | 12 | 5% | 16 MiB |
| balanced | 24 | 15% | 32 MiB |
| smooth | 30 | 30% | 64 MiB |

指定數值優先於模式。可用 `kuai conf r fps`、`kuai conf r max_cpu`、`kuai conf r max_memory` 清除個別限制。程式依編碼與寫入耗時估算負載，趕不上時會跳格。快取預算涵蓋解壓素材和可重用的文字列，整個程序的記憶體還包含執行檔和輸出緩衝區。

在同一台 Windows x64 電腦，以 quadrant 真彩色編碼 108×64 字元的 100 格畫面，跑三輪的中位數為舊版 Python 3.12.10 執行環境 5,918 毫秒、Rust release 版 77 毫秒，兩者輸出雜湊相同。計時只涵蓋編碼和串接文字列。`kuai -B` 另以 80×24 模擬兩圈，略過等待，輸出位元組數是 SSH 壓縮前的資料量。

## 疑難排解與移除

- 字形缺角請試 `kuai -g half`。沒有顏色請試 `-c truecolor`，並檢查 TERM、COLORTERM 和 NO_COLOR。
- 若只顯示 Kuai Kuai，請確認使用互動終端機，視窗至少保留 18 欄、12 列。
- 先用 `kuai rm -p bash` 或 `kuai rm -p zsh` 移除啟動區塊，再移除自己安裝的執行檔。Debian 套件用 `sudo apt remove kuai`。使用者的設定與備份會保留。

本專案為非官方作品，與原廠無隸屬關係。商標及包裝圖案屬各權利人所有。程式採 [GPL-3.0-or-later](LICENSE)，不包含商標、圖案及預覽素材的使用授權。公開散布素材的授權尚未確認。
