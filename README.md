# kuai-terminal

A rotating bag of Kuai Kuai, right in your terminal.

![Rotating Kuai Kuai terminal rendering preview](docs/media/rotation.gif)

Original video artwork, terminal-default background, adaptive sizes, and three block-character rendering modes. No FFmpeg is required for playback.

![Front, 45-degree, side and back rendering previews](docs/media/views.png)

These previews reconstruct the quadrant/truecolor block cells; they are not terminal screenshots. GIF colors and playback timing may differ from live output. Font support varies by terminal.

Plays Kuai Kuai animation using colored block characters on POSIX terminals (with static single-frame output on Windows).
Download standalone Linux and macOS installers from [GitHub Releases](https://github.com/shanewu0907/kuai-terminal/releases). Standalone builds include Python; source installations require Python 3.10+. The project is not published to PyPI.

This branch bakes multiple pre-baked dimensions directly from high-resolution crops of the original video. During playback, it selects the largest baked size that fits and renders it 1:1 without runtime resampling. The area outside the packaging uses the terminal default background, preserving the printed 乖乖 artwork on the packaging without adding footer text.
`--glyph auto` conservatively selects half-block characters; before specifying `quadrant` or `sextant`, ensure your terminal font supports the corresponding Unicode block glyphs. Being able to encode text does not guarantee the font has the glyphs; if encoding fails, it falls back to half-blocks.
Version 3.1 provides separate Linux x86_64, macOS Apple Silicon and macOS Intel bundles, each with its own platform-checked `install.sh`.

## Installation

### Quick install: Linux and macOS

The same download script selects the correct native bundle for your system:

```sh
curl -fL https://raw.githubusercontent.com/shanewu0907/kuai-terminal/v3.1/tools/install-release.sh -o /tmp/kuai-install.sh
sh /tmp/kuai-install.sh
~/.local/bin/kuai --glyph quadrant --color truecolor
```

The script downloads v3.1 and its release checksum list over HTTPS, verifies the selected archive, and runs its bundled installer. No Python, pipx, Homebrew, sudo, shell-profile changes, or automatic startup. Pass `--prefix /your/prefix` to choose another location. Existing unrelated installations are preserved.

### Manual download: choose your platform

| Download | Requirements |
| --- | --- |
| `kuai-terminal-3.1-linux-x86_64.tar.gz` | Intel/AMD Linux, glibc 2.36+ (Debian 12 / Ubuntu 24.04+) |
| `kuai-terminal-3.1-macos-arm64.tar.gz` | Apple Silicon Mac, macOS 15+ |
| `kuai-terminal-3.1-macos-x86_64.tar.gz` | Intel Mac, macOS 15+ |

Download the matching archive from [v3.1](https://github.com/shanewu0907/kuai-terminal/releases/tag/v3.1). You do not need to download a separate checksum file for manual verification. GitHub automatically displays a `sha256:...` digest next to each uploaded asset. Calculate the downloaded file's digest and compare all 64 hexadecimal characters (letter case does not matter):

```sh
# Linux
sha256sum kuai-terminal-3.1-linux-x86_64.tar.gz
# macOS (Apple Silicon example; substitute macos-x86_64 for Intel)
shasum -a 256 kuai-terminal-3.1-macos-arm64.tar.gz
```

PowerShell can also verify a downloaded archive (this does not make a Linux/macOS binary runnable on Windows):

```powershell
Get-FileHash .\kuai-terminal-3.1-linux-x86_64.tar.gz -Algorithm SHA256
```

Only extract and install if the digest exactly matches GitHub's value for that filename. If it differs, stop and download again. [GitHub's asset digest documentation](https://github.blog/changelog/2025-06-03-releases-now-expose-digests-for-release-assets/).

The v3.1 automatic downloader and archive installers still use their checksum inventories internally; the release checksum file is retained for compatibility. GitHub's signed `gh release verify-asset` verification requires an immutable release; v3.1 is not immutable.

Extract the selected archive, enter its directory, and run its own `install.sh`. Apple Silicon example:

```sh
tar -xzf kuai-terminal-3.1-macos-arm64.tar.gz
cd kuai-terminal-3.1-macos-arm64
sh ./install.sh
~/.local/bin/kuai
```

For Linux or Intel Mac, substitute that platform's filename and directory. Every installer checks the OS, CPU architecture, minimum OS/library version and bundled checksums. Linux ARM64, Alpine/musl and older systems are not supported by these binaries.

The installer installs under `~/.local` (or `sh ./install.sh --prefix /your/prefix`). It preserves settings and does not modify `.bashrc`, `.zshrc`, `.profile` or other shell startup files. If a pipx or unrelated `kuai` command already occupies the target path, installation stops; choose a separate prefix or deliberately remove the old installation first. Use `~/.local/bin/kuai` directly if it is not on your PATH.

macOS binaries use ad-hoc signing and are not Apple-notarized. GitHub Actions validates native installation and terminal output; this does not verify Gatekeeper behavior after a browser download or font appearance in your terminal.

Update checking is not implemented in this release. Download a newer installer from Releases and run it to update an installation managed by this installer. Previous version directories are retained.

### Install from source

```sh
pipx install .
# or
python3 -m pip install --user .
```

Python on systems like Ubuntu 24.04 may disallow `pip --user` (externally-managed-environment); use pipx instead.
If `kuai` is not found, verify that `~/.local/bin` is in your `PATH`, or use `python3 -m kuai_terminal` (when installed with pip).
Installing the package **does not** automatically modify shell configuration.

## Usage

```sh
kuai                                  # Play one turn (4 seconds), press any key to skip
kuai --seconds-per-turn 2 --loops 3   # --loops 0 for infinite
kuai --height 15 --info               # Fixed height in rows, display hostname / distro / uptime
kuai --clear                          # Clear image after playback (default is --keep)
kuai --color truecolor                # auto / truecolor / 256 / mono
kuai --static                         # Display front frame only (retained on screen)
kuai --glyph sextant                  # auto / sextant / quadrant / half
kuai --size-mode auto                 # Fit the current window; grow and shrink on resize
kuai --height 34                      # Use a fixed target height for this invocation
```

- Automatic size selects the largest baked variant that fits the current window and ignores the stored fixed height. `--height auto` also selects automatic size. Fixed size (`--height N`, or `--size-mode fixed` with a saved height) keeps that target and shrinks only when necessary to fit. Baked heights are discrete; the nearest smaller height is used.
- SSH typically does not forward `COLORTERM`, so `auto` uses 256 colors; if the terminal supports truecolor, specify `--color truecolor`.
- `auto` respects `NO_COLOR`. Non-UTF-8 environments fall back to monochrome ASCII.
- When output is not a terminal or `TERM=dumb`, plain text is output without animation or ANSI escape codes.
- Animation uses the alternate screen and absolute cursor positions. Resize clears only that temporary screen, never the normal shell history. The animation timeline continues while a window is too small to draw. On exit, the previous screen is restored and one front image is printed if `--keep` is enabled. `--clear` restores the previous screen without printing an image. Static output never enters the alternate screen.
- Animated rows are overwritten directly instead of erased first, preventing an empty row from appearing between incoming SSH fragments. Frames use DEC 2026 synchronized output where supported; other terminals ignore the private mode and overwrite directly. A resize clear is batched with the replacement frame. Actual visual results still depend on the terminal emulator and connection; a single Python write is not an atomic screen update.

## Configuration

```sh
kuai configure
```

Stored in `$XDG_CONFIG_HOME/kuai-terminal/config.json` (defaults to `~/.config/kuai-terminal/config.json`); command-line options take precedence.

| Field | Default | Description |
| --- | --- | --- |
| `scope` | `"all"` | Autoplay scope: `all` (all interactive terminals), `ssh` (SSH only), `manual` (manual only) |
| `seconds_per_turn` | `4` | Seconds per turn, 0.1–3600 |
| `loops` | `1` | Number of loops, 0 for infinite |
| `height` | `null` | Image height in rows (2–500), `null` for auto |
| `size_mode` | `"auto"` | `auto` fits the current window; `fixed` uses a numeric `height` target |
| `info` | `false` | Display system information |
| `keep` | `true` | Retain front frame after exit |
| `color` | `"auto"` | `auto` / `truecolor` / `256` / `mono` |
| `glyph` | `"auto"` | `auto` / `sextant` / `quadrant` / `half`; `auto` conservatively uses half-blocks |

For a compatible higher-detail view, use `kuai --glyph quadrant --color truecolor --size-mode auto`. The largest baked size is 152 columns by 90 rows and needs at least 153 columns by 92 rows of terminal space. Other baked heights are 10, 14, 18, 22, 26, 30, 34, 38, 46, 54, 64 and 76. The bag's aspect ratio is preserved; width can limit height. The image grows in baked-size steps rather than continuously. Use `kuai configure` to persist a size mode and fixed height across runs. Existing configuration files with a numeric height are migrated to fixed sizing until automatic size is selected explicitly.

Sextant characters produce black lines in this user's terminal, while half-block and quadrant output were reported normal; use quadrants there. Exact font/terminal compatibility remains unverified.

Exhaustive two-color fitting costs more CPU in sextant mode, especially with 256 colors; the timed player skips frames when it cannot keep up. Fixed-speed preview animations do not prove real-time playback performance.

## Play on Terminal Startup

```sh
kuai install-hook                 # Selects based on $SHELL; or use --shell bash / --shell zsh
kuai uninstall-hook
```

Adds a marked block to `~/.bashrc` or `${ZDOTDIR:-~}/.zshrc`, leaving other contents unchanged.
Before modification, a backup named `.kuai-backup-<timestamp>` is created in the same directory; if the file is modified concurrently or markers are damaged, nothing is written.
The block uses the absolute Python path at installation time and does not depend on `PATH`; re-run `install-hook` after recreating a pipx environment or changing Python versions.
bash login shells (including SSH) must source `~/.bashrc` from `~/.profile` or `~/.bash_profile`, which is standard on Ubuntu.
When using Powerlevel10k instant prompt, place the block before its configuration.

## Uninstallation

Remove the hook first, then uninstall the package:

```sh
kuai uninstall-hook               # If installed for both shells, run once for each with --shell
pipx uninstall kuai-terminal      # Or python3 -m pip uninstall kuai-terminal
rm -r ~/.config/kuai-terminal     # Optional: remove configuration
```

Backup files are retained and can be removed manually.

## Testing

To build the standalone installer on Linux x86_64, use the pinned Debian 12/Python 3.12 builder (includes PyInstaller 6.22.3 and binutils):

```sh
docker build -f tools/standalone.Dockerfile -t kuai-terminal-builder .
docker run --rm --user "$(id -u):$(id -g)" \
  -v "$PWD:/work/src" -w /work/src kuai-terminal-builder \
  python tools/build_standalone.py --output-dir /work/src/dist
```

On macOS 15+, build on the target CPU architecture:

```sh
python3 -m pip install pyinstaller==6.22.3
MACOSX_DEPLOYMENT_TARGET=15.0 python3 tools/build_standalone.py --output-dir dist
```

The `Standalone packages` GitHub Actions workflow builds and tests all three native targets. Each build produces a standalone archive and a matching source archive. Distribution-specific third-party license notices are included in Linux bundles. Source archives use an explicit whitelist and exclude Git history and machine-specific verification logs.

```sh
python3 -m unittest discover -s tests -t .
```

PTY tests run only on POSIX systems (static output is tested on Windows).

## Source Code License

The kuai-terminal source code is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version (**GPL-3.0-or-later**).

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See [LICENSE](LICENSE) for the full license text.

## Asset Provenance and Rights

Frames were captured from a user-provided video; see [active variant provenance](kuai_terminal/assets/variants/PROVENANCE.md) for source details and SHA-256 hashes. [Legacy provenance](kuai_terminal/assets/PROVENANCE.md) describes the older root assets retained for regression checks.
Redistribution permissions for the third-party trademark and video assets have not been independently verified. Their inclusion does not claim ownership, official affiliation or endorsement.
The source-code license above does not grant rights to third-party trademarks, packaging artwork or video material. These retain their existing rights and provenance.
