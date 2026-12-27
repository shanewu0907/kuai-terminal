# Releasing kuai-terminal

Use `dev` for development and merge reviewed work to `main`. Keep `legacy-python` for the old line. Do not package `reference/`. Keep the GPL license and corresponding source available alongside binaries. Confirm artwork permissions and the public notice before publication.

## Local packaging

Python 3.11+ needs only its standard library. Use a current stable Rust toolchain. Before compiling, set `RUSTFLAGS` to remap local paths. In PowerShell use `$env:RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src"`. In Bash use `export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src"`. For paths containing spaces use Cargo's encoded rustflags. From the workspace root, with the Rust target already provisioned, run

```text
cargo build --release --locked --bin kuai --target x86_64-unknown-linux-musl
python packaging/package.py linux-x86_64 --output-dir dist/v3.2.0
```

The script reads the crate version and target binary. Use a fresh output directory per platform. Other selectors are `linux-arm64`, `macos-arm64` and `macos-x86_64`. Use `--binary PATH` for an alternate build location. Local packaging does not run the binary. Validate on the intended OS.

Users can verify a single asset with `shasum -a 256 FILE` against the matching SHA256SUMS line. Extract the archive and run `sh install.sh` to install into `~/.local/bin`. An existing kuai is preserved. For a previous local installation review `./kuai migrate --check`, then run `./kuai migrate` from the extracted directory. The installer does not edit shell profiles. Debian packages install `/usr/bin/kuai`. Avoid a shadowing copy earlier on PATH.

## Draft and publication

1. Update the crate version, lockfile, documentation and `packaging/notes.md`. Use `X.Y.Z` or `X.Y.Z-beta.N`. The corresponding tags are prefixed with `v`. Debian orders `X.Y.Z~beta.N` before the final version.
2. In [Native packages](../.github/workflows/release.yml), pull requests and pushes to main and dev run release tests on four [GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners). Each runs the CLI smoke test in an isolated home. Linux runs the PTY suite against static musl builds. Each job checks benchmark JSON and validates the extracted installer under a temporary prefix. Linux also extracts the Debian package. Benchmark JSON stays in the individual CI artifacts.
3. For an approved draft, dispatch the workflow on main with **draft** enabled. All four jobs must pass. Review the draft commit, generated notes, prerelease setting, four archives, two Debian packages and combined SHA256SUMS. Verify source availability. The workflow does not notarize macOS binaries or publish the draft.
4. Only after explicit release approval, manually publish on GitHub. Never replace an existing version's binaries. Fix issues in a new version. APT updates are separate and require their own signing approval.

## Separate APT repository

Copy the **contents** of [packaging/apt-repo](../packaging/apt-repo), including its hidden `.github` directory, to the root of `shanewu0907/apt` on protected main. Do this only when provisioning is authorized. Follow its [operator checklist](../packaging/apt-repo/README.md). Neither repository needs a cross-repository write token. The Pages site and keys require separate setup.
