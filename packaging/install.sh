#!/bin/sh
set -eu
dest=${PREFIX:-"$HOME/.local"}/bin
(umask 022; mkdir -p "$dest")
if [ -e "$dest/kuai" ] || [ -L "$dest/kuai" ] || command -v kuai >/dev/null 2>&1; then
    printf '%s\n' 'Existing kuai found. From the extracted directory, run ./kuai migrate --check then ./kuai migrate.' >&2
    exit 1
fi
tmp=$(mktemp "$dest/.kuai.XXXXXXXX")
trap 'rm -f "$tmp"' EXIT
install -m 755 "$(dirname "$0")/kuai" "$tmp"
ln "$tmp" "$dest/kuai"
printf 'Installed %s/kuai\n' "$dest"
