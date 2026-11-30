#!/bin/sh
set -eu

version=3.1
base="https://github.com/shanewu0907/kuai-terminal/releases/download/v${version}"

die() { printf 'install-release.sh: %s\n' "$1" >&2; exit 1; }
case "$(uname -s)/$(uname -m)" in
    Linux/x86_64) target=linux-x86_64 ;;
    Darwin/arm64) target=macos-arm64 ;;
    Darwin/x86_64) target=macos-x86_64 ;;
    *) die 'Supported platforms: Linux x86_64, macOS arm64, macOS x86_64.' ;;
esac
archive="kuai-terminal-${version}-${target}.tar.gz"
for command in curl tar mktemp awk; do
    command -v "$command" >/dev/null 2>&1 || die "Required command not found: $command"
done
if command -v sha256sum >/dev/null 2>&1; then
    checksum=sha256sum
elif command -v shasum >/dev/null 2>&1; then
    checksum='shasum -a 256'
else
    die 'sha256sum or shasum is required.'
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/kuai-download.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
curl --fail --location --proto '=https' --tlsv1.2 --output "$work/SHA256SUMS" "$base/SHA256SUMS"
digest=$(awk -v name="$archive" '$2 == name {print $1}' "$work/SHA256SUMS")
[ "${#digest}" -eq 64 ] || die 'Missing or invalid release checksum.'
case "$digest" in *[!0-9a-f]*) die 'Invalid release checksum.' ;; esac
curl --fail --location --proto '=https' --tlsv1.2 --output "$work/$archive" "$base/$archive"
printf '%s  %s\n' "$digest" "$work/$archive" | $checksum -c - >/dev/null
tar -xzf "$work/$archive" -C "$work"
sh "$work/kuai-terminal-${version}-${target}/install.sh" "$@"
