"""Generate package-manager manifests from the verified release asset directory."""
import argparse
import hashlib
import json
import re
from pathlib import Path

from package import VERSION

REPO = "https://github.com/shanewu0907/kuai-terminal"
IDENTIFIER = "shanewu0907.KuaiTerminal"
MANIFEST_VERSION = "1.6.0"


def bundle(assets, platform, suffix):
    name = f"kuai-terminal-{VERSION}-{platform}.{suffix}"
    matches = []
    for line in (assets / "SHA256SUMS").read_text().splitlines():
        fields = line.split(maxsplit=1)
        if len(fields) == 2 and fields[1].lstrip("*") == name:
            matches.append(fields[0].lower())
    with (assets / name).open("rb") as release:
        digest = hashlib.file_digest(release, "sha256").hexdigest()
    if matches != [digest]:
        raise ValueError(f"Missing, repeated, or invalid checksum for {name}")
    return f"{REPO}/releases/download/v{VERSION}/{name}", digest


def homebrew(intel, arm):
    return f'''class Kuai < Formula
  desc "Animated Kuai Kuai for the terminal"
  homepage "{REPO}"
  version "{VERSION}"
  license "GPL-3.0-or-later"
  depends_on :macos

  on_intel do
    url "{intel[0]}"
    sha256 "{intel[1]}"
  end

  on_arm do
    url "{arm[0]}"
    sha256 "{arm[1]}"
  end

  def install
    bin.install "kuai"
  end

  test do
    assert_match "{VERSION}", shell_output("#{{bin}}/kuai --version")
  end
end
'''


def scoop(x64, arm64):
    return json.dumps({
        "version": VERSION,
        "description": "Animated Kuai Kuai for the terminal",
        "homepage": REPO,
        "license": "GPL-3.0-or-later",
        "architecture": {
            arch: {"url": url, "hash": digest}
            for arch, (url, digest) in [("64bit", x64), ("arm64", arm64)]
        },
        "bin": "kuai.exe",
    }, indent=2) + "\n"


def winget(x64, arm64):
    common = f'''PackageIdentifier: {IDENTIFIER}
PackageVersion: "{VERSION}"
'''
    end = f"ManifestVersion: {MANIFEST_VERSION}\n"
    installer = common + '''InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
  - RelativeFilePath: kuai.exe
    PortableCommandAlias: kuai
Installers:
'''
    for arch, (url, digest) in [("x64", x64), ("arm64", arm64)]:
        installer += f'''  - Architecture: {arch}
    InstallerUrl: {url}
    InstallerSha256: {digest.upper()}
'''
    locale = common + f'''PackageLocale: en-US
Publisher: shanewu0907
PackageName: Kuai Terminal
PackageUrl: {REPO}
License: GPL-3.0-or-later
LicenseUrl: {REPO}/blob/v{VERSION}/LICENSE
ShortDescription: Animated Kuai Kuai for the terminal
ManifestType: defaultLocale
'''
    directory = f"WinGet/s/shanewu0907/KuaiTerminal/{VERSION}/{IDENTIFIER}"
    return {
        f"{directory}.yaml": common + "DefaultLocale: en-US\nManifestType: version\n" + end,
        f"{directory}.installer.yaml": installer + "ManifestType: installer\n" + end,
        f"{directory}.locale.en-US.yaml": locale + end,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("assets", type=Path)
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+(-(alpha|beta)\.\d+)?", VERSION):
        parser.error("use X.Y.Z or X.Y.Z-alpha.N or X.Y.Z-beta.N")
    if args.output_dir.exists() and any(args.output_dir.iterdir()):
        parser.error("choose a fresh output directory")
    mac_intel = bundle(args.assets, "macos-x86_64", "tar.gz")
    mac_arm = bundle(args.assets, "macos-arm64", "tar.gz")
    windows_x64 = bundle(args.assets, "windows-x86_64", "zip")
    windows_arm = bundle(args.assets, "windows-arm64", "zip")
    files = {
        "Homebrew/Formula/kuai.rb": homebrew(mac_intel, mac_arm),
        "Scoop/bucket/kuai.json": scoop(windows_x64, windows_arm),
        **winget(windows_x64, windows_arm),
    }
    for name, body in files.items():
        path = args.output_dir / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("x", encoding="utf-8", newline="\n") as manifest:
            manifest.write(body)


if __name__ == "__main__":
    main()
