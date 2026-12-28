# Native packages

The crate version is the release version. Each of the six native targets produces
a SHA256SUMS file alongside its packages. The collection job verifies those
files and builds a combined SHA256SUMS and a package-manager manifest bundle.

| Platform | Build target | Packages |
| --- | --- | --- |
| Linux x86_64 | x86_64-unknown-linux-musl | tar.gz, amd64 DEB, x86_64 RPM |
| Linux ARM64 | aarch64-unknown-linux-musl | tar.gz, arm64 DEB, aarch64 RPM |
| macOS Intel | x86_64-apple-darwin | tar.gz |
| macOS Apple Silicon | aarch64-apple-darwin | tar.gz |
| Windows x64 | x86_64-pc-windows-msvc | tar.gz, ZIP |
| Windows ARM64 | aarch64-pc-windows-msvc | tar.gz, ZIP |

## Windows standalone installation

From Windows PowerShell 5.1 or PowerShell 7, run this in your terminal to install
the latest stable release after its Windows packages are published.

```powershell
& ([ScriptBlock]::Create((Invoke-RestMethod https://raw.githubusercontent.com/shanewu0907/kuai-terminal/main/install.ps1)))
```

To select a particular release, add `-Version 4.0.0-beta.1` to the command and use
a published version that has packages for Windows. For local artifacts, keep the
original archive name and pass the archive and its SHA256SUMS to the checked-out
script.

```powershell
.\install.ps1 -Archive .\out\kuai-terminal-4.0.0-beta.1-windows-x86_64.tar.gz -ChecksumFile .\out\SHA256SUMS
```

The script checks the archive hash and processor, then installs
`%LOCALAPPDATA%\Programs\kuai\kuai.exe`. The current PowerShell session can run
`kuai` immediately. For permanent shell access, add that directory to your user
PATH. For upgrade, rollback, or removal of this standalone installation, use
`kuai update`, `kuai update --rollback`, or `kuai uninstall`.

## Local package builds

Build the listed Rust target with `cargo build --release --locked --bin kuai
--target TARGET`. Apply the path remapping described in [Release
procedures](RELEASE.md) before building. With Python 3.11 or later, pass the
platform and a fresh output directory to the packager.

```text
python packaging/package.py windows-x86_64 --output-dir dist/windows-x86_64
python packaging/package.py linux-arm64 --output-dir dist/linux-arm64
```

Other selectors are `windows-arm64`, `linux-x86_64`, `macos-x86_64` and
`macos-arm64`. Use `--binary PATH` for an alternate binary location. Linux
packaging requires `rpmbuild` for RPM output. Pass `--skip-rpm` to package only
the DEB and tarball from Linux, including from a non-Linux build host. An RPM
installs `/usr/bin/kuai` and its license. Once the release is available,
download the RPM for your processor, compare its hash with SHA256SUMS, and
install it using `sudo dnf install ./FILENAME.rpm`. RPM versions use `~` for
prereleases so the stable version sorts after them.

Rust users can install from a checkout of the chosen version with
`cargo install --locked --path crates/kuai-terminal`.

## Homebrew, Scoop and WinGet

CI generates `package-manager-manifests.zip` with a Homebrew formula, Scoop
manifest, and multi-file WinGet manifest. They reference exact versioned
archives and their SHA-256 hashes. The RPM, Homebrew, Scoop, WinGet and
standalone installs all contain the same binary bytes for each architecture.
Use the original package manager to update or remove managed installs.

After publication of the matching GitHub release, maintainers can validate
and submit or host the manifests in their respective package repositories.
The draft workflow keeps manifests with the release assets. The package
repositories require a separate submission or deployment. Install
instructions for a source become usable once the source has accepted that
version and exposed it to users. Alpha and beta versions should be tested in
a separate source or local manifest before considering a stable submission.

To regenerate the files from combined release assets, run
`python packaging/manifests.py ASSET_DIRECTORY --output-dir manifests`.
The generator verifies the selected archives against the combined SHA256SUMS.
