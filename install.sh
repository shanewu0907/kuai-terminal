#!/bin/sh
# Standalone installer. Run as a regular user, without sudo.
set -eu
main() {
    case "$(uname -s)" in Linux) os=linux ;; Darwin) os=macos ;; *) echo 'Requires Linux or macOS.' >&2; exit 1 ;; esac
    case "$(uname -m)" in x86_64|amd64) arch=x86_64 ;; arm64|aarch64) arch=arm64 ;; *) echo 'Unsupported processor.' >&2; exit 1 ;; esac
    case "$*" in ''|--upgrade) ;; *) echo 'Usage: sh install.sh [--upgrade]' >&2; exit 2 ;; esac
    dest="$HOME/.local/bin/kuai"
    if [ -e "$dest" ] || [ -L "$dest" ]; then
        if [ "$#" = 0 ]; then
            echo 'Existing local kuai preserved. To migrate it, rerun with sh -s -- --upgrade.' >&2
            exit 1
        fi
    elif command -v kuai >/dev/null 2>&1; then
        echo 'A system installation already exists. Update it with its package manager.' >&2
        exit 1
    fi
    temp=$(mktemp -d)
    trap 'rm -rf -- "$temp"' EXIT
    cd "$temp"
    base=https://github.com/shanewu0907/kuai-terminal/releases
    fetch() { curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 "$1" -o "$2"; }
    fetch "$base/latest/download/SHA256SUMS" sums
    name=$(awk -v suffix="-$os-$arch.tar.gz" '$2 ~ /^kuai-terminal-[0-9]+[.][0-9]+[.][0-9]+-/ && substr($2,length($2)-length(suffix)+1)==suffix {print $2}' sums)
    [ "$(printf '%s\n' "$name" | grep -Ec "^kuai-terminal-[0-9]+[.][0-9]+[.][0-9]+-$os-$arch[.]tar[.]gz$")" = 1 ] || exit 1
    case "$name" in *[!a-zA-Z0-9._-]*) exit 1 ;; esac
    dir=${name%.tar.gz}
    version=${dir#kuai-terminal-}
    version=${version%%-*}
    fetch "$base/download/v$version/$name" "$name"
    awk -v file="$name" '$2==file {print $1 "  " file}' sums > selected
    if command -v sha256sum >/dev/null 2>&1; then sha256sum -c selected; else shasum -a 256 -c selected; fi
    tar -xzf "$name" "$dir/kuai" "$dir/install.sh"
    if [ -e "$dest" ] || [ -L "$dest" ]; then
        "$dir/kuai" migrate --check
        "$dir/kuai" migrate
    else
        PREFIX="$HOME/.local" sh "$dir/install.sh"
    fi
    "$dest" -v
    case ":$PATH:" in *":$HOME/.local/bin:"*) echo 'Run kuai' ;; *) echo 'Run ~/.local/bin/kuai or add ~/.local/bin to PATH' ;; esac
}
main "$@"
