The Rust edition of **kuai-terminal** ships as a standalone executable with embedded artwork. Linux users can choose a static musl archive or the Debian package. macOS archives are separate for Intel and Apple Silicon.

### What's new

- Choose green, yellow, red or gray with `kuai -b red`. Run `kuai -L en -h` for shortcuts in English.
- Save presets, export settings and switch between English, Traditional Chinese, Simplified Chinese, Japanese and Korean.
- Use `kuai --eco` on a slower link, or tune FPS, CPU target and frame cache. SSH autoplay defaults to once per connection.

Verify the archive against SHA256SUMS before extracting it. Run `sh install.sh` to install under `~/.local/bin`. Shell startup files are left untouched. For an existing user installation, run `./kuai migrate --check` from the extracted directory and review the plan before running `./kuai migrate`.

The macOS builds are not notarized. The Debian packages are standalone downloads. The signed APT feed is pending separate setup.

[繁體中文使用說明](https://github.com/shanewu0907/kuai-terminal/blob/v3.2.0/README.zh-TW.md)

This is an unofficial project. The code license does not grant rights to the artwork or trademarks.
