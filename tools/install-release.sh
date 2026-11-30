#!/bin/sh
set -eu

# Published v0.3.0 artifact; update version and digest together for a new release.
version=0.3.0
archive="kuai-terminal-${version}-linux-x86_64.tar.gz"
digest=5bc33187570486a6ed9e5db356bb7960210f320d1c4192a08077669ccfb4311b
base="https://github.com/shanewu0907/kuai-terminal/releases/download/v${version}"

die() { printf 'install-release.sh: %s\n' "$1" >&2; exit 1; }
case "$(uname -s)/$(uname -m)" in
    Linux/x86_64) ;;
    Darwin/*) die 'For macOS, install pipx, then run: pipx install https://github.com/shanewu0907/kuai-terminal/archive/refs/tags/v0.3.0.tar.gz' ;;
    *) die 'This standalone download requires Linux x86_64. See README for source installation.' ;;
esac
for command in curl sha256sum tar mktemp; do
    command -v "$command" >/dev/null 2>&1 || die "Required command not found: $command"
done
work=$(mktemp -d "${TMPDIR:-/tmp}/kuai-download.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
curl --fail --location --proto '=https' --tlsv1.2 --output "$work/$archive" "$base/$archive"
printf '%s  %s\n' "$digest" "$work/$archive" | sha256sum -c - >/dev/null
tar -xzf "$work/$archive" -C "$work"
sh "$work/kuai-terminal-${version}-linux-x86_64/install.sh" "$@"
