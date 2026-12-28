# kuai-terminal

[繁體中文](README.zh-TW.md) · [Release checklist](docs/RELEASE.md) · [CLI reference](#commands)

![Stars](https://img.shields.io/github/stars/shanewu0907/kuai-terminal)
![Downloads](https://img.shields.io/github/downloads/shanewu0907/kuai-terminal/total)
![Latest public release](https://img.shields.io/github/v/release/shanewu0907/kuai-terminal)
![Code license](https://img.shields.io/badge/code-GPL--3.0--or--later-blue)

A spinning green bag of Kuai Kuai for your terminal. In Taiwan, people sometimes put this snack next to a server as a wish that it will “behave.” Run `kuai` to give your shell the same good-luck charm. Press any key to get back to work.

![Rotation preview from the original artwork](docs/media/rotation.gif)

**4.0.0** supports Windows and Linux on x86-64 and ARM64, plus Intel and Apple Silicon Macs. See [Releases](https://github.com/shanewu0907/kuai-terminal/releases) for downloads and SHA256SUMS.

## What’s new in 4.0

[Install a prebuilt package](#install) or build from source with
`cargo install --locked --path crates/kuai-terminal` and use `kuai`.
See [native packaging](docs/packaging.md) for the local installers.

| Try | What it does |
| --- | --- |
| `kuai -b lucky` | One roll per launch, 80% green, 20% divided equally among nine other fixed colors |
| `kuai -G` | Show high-resolution GIF frames on SIXEL terminals, with a fallback to blocks. |
| `kuai -8 -a spin,reverse,bounce,shake -s 2 -l 1` | Play one sequence, two seconds per effect. Also supports pingpong, direction, fade and random. |
| `kuai -b rainbow -a pingpong -e` | Color animation in eco mode |
| `kuai -i -F os,cpu,ram,disk,colors -D below -A cyan` | Select, order and style system info. Collection is off by default. |
| `kuai cfg` | Arrow keys and Enter to edit and save, Esc to go back. Use `cfg --text` for prompts. |
| `kuai -L en -w` | Save English. Without `-w`, overrides last for this run. |
| `kuai th c cat.png --remove-bg --resize 220x250` | Build a theme from PNG or GIF. MP4 and WebM require FFmpeg with fd input. Optional `--crop X,Y,W,H`. |
| `kuai th p cat` | Preview. Select with `th s cat`, export with `th e cat cat.zip`, import with `th i cat.zip`, restore with `th r`. |
| `kuai dr` | Check installation, terminal and config |

Standalone builds support `kuai up --check`, `up --beta`, `up --version VERSION`,
`up --rollback` and `un`. Use the original package manager for managed
installations. Portable builds cannot replace themselves.
Updates default to manual. Set `-U notify -w` or `-U download -w` for daily
checks outside SSH and login hooks. Installation requires confirmation.

## Install

On **Windows**, download the [x64 ZIP](https://github.com/shanewu0907/kuai-terminal/releases/download/v4.0.0/kuai-terminal-4.0.0-windows-x86_64.zip) or [ARM64 ZIP](https://github.com/shanewu0907/kuai-terminal/releases/download/v4.0.0/kuai-terminal-4.0.0-windows-arm64.zip), extract it and run `.\kuai.exe` in PowerShell. A [PowerShell installer](docs/packaging.md) is also available.

The signed APT feed updates separately and may lag behind GitHub Releases. On **Ubuntu or Debian** (amd64 or arm64), this [script](https://github.com/shanewu0907/apt/blob/main/install.sh) adds the project's signed APT repository and installs Kuai. It requires curl and administrator access.

~~~sh
curl -fsSL https://shanewu0907.github.io/apt/install.sh | sh
kuai
~~~

Future versions arrive with `sudo apt update && sudo apt upgrade`. To install or update just Kuai after setup, run `sudo apt update && sudo apt install kuai`. If a personal copy takes precedence, run `type -a kuai` and review `/usr/bin/kuai migrate --check` before switching.

For **macOS or standalone Linux**, the [user installer](install.sh) checks the release SHA-256 and installs to `~/.local/bin/kuai` without sudo.

~~~sh
curl -fsSL https://raw.githubusercontent.com/shanewu0907/kuai-terminal/main/install.sh | sh
~~~

Existing personal installations are preserved by default. See the migration steps below before using `sh -s -- --upgrade` in place of `sh`.

## Source and manual installation

With a current stable Rust toolchain, run this from the source root.

```sh
cargo run --release --locked --bin kuai -- -g quadrant -c truecolor
```

For a new installation from a verified Linux or macOS archive, extract it and run `sh install.sh` inside its directory. It installs `~/.local/bin/kuai`. Add that directory to PATH if needed. Use the signed APT repository for Debian packages.

For an existing user installation, run the **new** executable from its extracted directory. First inspect the paths and hashes.

```sh
./kuai migrate --check -p bash
./kuai migrate -p bash
```

Migration handles an existing `~/.local/bin/kuai` file or pipx link and only replaces an existing marked hook for the selected shell. It keeps the Python environment, settings and a rollback copy under `~/.local/bin/.kuai-migration`. Run `kuai mg -u -p bash` to restore the previous entry and hook. Later edits to a migrated hook block automatic rollback. Use `-p zsh` for Zsh. After a Debian package install use `/usr/bin/kuai migrate` for a shadowing local entry so the link follows package upgrades.

## Choose a color

### Image mode

`kuai -G` or `kuai --gif` plays the bundled 100-frame GIF at up to 320×378 via SIXEL. Use at least 41 columns and 25 rows. Combine it with `-b rainbow` or `-e` for slower connections. If the terminal does not report SIXEL support, playback falls back to the original character renderer. Select it directly with `kuai -8` or `kuai --8bit`. This is independent of `-c 256`. Save with `kuai conf s display gif` or `kuai conf s display 8bit`.

Over SSH, support depends on the client terminal. In VS Code enable `terminal.integrated.enableImages` and keep GPU acceleration set to auto or on. Some Linux consoles and Ubuntu terminals support only character output.

The GIF has a transparent background. After enabling terminal images in VS Code, create a new terminal and reconnect over SSH. If the image renderer is unavailable, use `-8` for character output.

In 4.0, `-b` also accepts blue, purple, pink, orange, white, black, six-digit HEX and decimal RGB. Only the green wrapper is recolored. Use `-c truecolor` for full color.

```sh
kuai -b rainbow -s 4 -l 2
kuai -b breathing
kuai -b cycle
kuai -b random
kuai -b '#FF69B4'
kuai -b 255,105,180
```

Rainbow moves a gradient across the bag, breathing pulses the green brightness, and cycle changes the whole wrapper hue. Each repeats once per turn. Static mode uses the first frame. Random chooses once per run. Save a mode with `kuai conf s tint rainbow`, or restore green with `kuai conf r tint`. Export your settings before switching back to 3.2, which cannot read the new colors.

![Green, yellow, red and gray front frames rendered by kuai-render](docs/media/colors.png)

```sh
kuai -b green -s 3 -l 2
kuai -b yellow -S
kuai -b red -c truecolor -g quadrant
kuai -b gray --save
```

The four previews show the source sprites. Terminal output depends on font and color support. `-b` changes the bag. `-c` changes terminal encoding. Monochrome uses a brightness ramp.

## SSH and local shells

```sh
kuai config set scope ssh
kuai config set playback once
kuai install-hook --shell bash
```

The shell hook is opt-in. With no settings, scope is `all`. Use `ssh` for remote sessions or `manual` to disable autoplay. The default `once` remembers up to 256 hashed SSH connection/TTY identities in the user's state directory. No address is saved in plain text. Identical reused session identifiers can be suppressed until eviction. Nested tmux and screen sessions are skipped. `always` opts into repeats. `cooldown` shares a timer across the user's terminals.

```sh
kuai conf s playback cooldown
kuai conf s cooldown 600
kuai rm -p bash
```

The hook checks interactive mode, stdin, stdout and TERM. Ordinary remote commands and redirected startup calls stay silent. Manual playback bypasses the timer. No daemon or network access is required.

## Commands

| Short | Full | Values or effect |
|---|---|---|
| cfg | configure | Interactive basic preferences |
| in / rm | install-hook / uninstall-hook | Add or remove the marked startup block |
| -p | --shell | bash, zsh |
| -b | --tint | green, yellow, red, gray |
| -c | --color | auto, truecolor, 256, mono |
| -g | --glyph | auto, half, quadrant, sextant |
| -s / -l | --seconds-per-turn / --loops | 0.1–3600 seconds, 0–1000000 turns. Zero turns repeats indefinitely |
| -H / -m | --height / --size-mode | auto or 2–500 rows, auto or fixed |
| -i / -I | --info / --no-info | System information, off by default |
| -k / -C | --keep / --clear | Keep front frame or clear on exit |
| -S | --static | Front frame only |
| -L | --lang | auto, en, zh-TW, zh-CN, ja, ko |
| -w | --save | Persist playback options before running |
| -P / -e | --performance / --eco | auto, eco, balanced, smooth. -e selects eco |
| -f / -u / -M | --fps / --max-cpu / --max-memory | 1–30 FPS, 1–100% of one core, 16–4096 MiB cache budget |
| -B | --benchmark | Offline JSON report |
| -h / -v | --help / --version | Help or version |
| mg | migrate | Check (-n, --check), migrate, undo (-u, --undo) |
| conf | config | get/g, set/s, list/l, reset/r, import/i, export/e |
| ps | preset | save/s, load/o, list/l, delete/d |

```sh
kuai -L en -h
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

Use `kuai conf r` to reset all settings. A preset stores a copy of the saved settings. Loading replaces the current settings. Names allow 1–64 ASCII letters, digits, underscores and hyphens. Exports require a new file. The default file is `~/.config/kuai-terminal/config.json`. An absolute `XDG_CONFIG_HOME` replaces `~/.config`. Language priority is CLI, `KUAI_LANG`, saved language, system locale, English. Translation resources live under [locales](crates/kuai-terminal/src/locales).

## Resource use

| Profile | FPS ceiling | CPU target | Cache budget |
|---|---:|---:|---:|
| auto | 30 | 10% | 32 MiB |
| eco | 12 | 5% | 16 MiB |
| balanced | 24 | 15% | 32 MiB |
| smooth | 30 | 30% | 64 MiB |

Explicit limits override profile values. Use `kuai conf r fps`, `kuai conf r max_cpu` or `kuai conf r max_memory` to remove an override. Slow frames and terminal writes increase the delay between updates. The CPU target uses elapsed work time as an estimate. The memory budget covers decoded sprites and reusable rows. Actual process memory includes the executable, allocator and output buffers. Only one size stays decoded per rendering thread.

On one Windows x64 machine, encoding the same 100 quadrant/truecolor frames at 108×64 cells took a median **5,918 ms** with the archived Python 3.1 renderer on Python 3.12.10 and **77 ms** with Rust release mode. Each ran three times with the same concatenated output SHA-256. This measures encoding and joining rows in memory. SSH, terminal drawing and playback delays are excluded.

Run `cargo run --release --locked -p kuai-render --example compare` for the Rust comparison. `tools/compare.py` needs a local Python 3.1 project snapshot in `reference/python-3.1`. The normal test suite uses checked-in hashes for 11,700 frames. `kuai -B` measures two simulated turns at 80×24 with waits skipped. Its byte count measures assembled output before SSH compression.

## Troubleshooting and removal

- Missing blocks? Try `kuai -g half`. For no color, check TERM, COLORTERM and NO_COLOR or request `-c truecolor`.
- Only “Kuai Kuai” appears? Use an interactive terminal with room for at least 17×10 cells plus margins. Redirected manual output is plain text.
- To uninstall, first run `kuai rm -p bash` or `kuai rm -p zsh`. Remove the standalone file installed by the script or run `sudo apt remove kuai` for a Debian package. This keeps settings and backups.

## Rights

Unofficial fan project, unaffiliated with the manufacturer. Trademarks and packaging artwork belong to their respective owners. Code is [GPL-3.0-or-later](LICENSE). This license does not grant rights to the artwork, previews or trademarks. Permission for public redistribution of the artwork has not been confirmed.
