#!/bin/sh
set -eu

# Build-time minimum glibc version injected by tools/build_standalone.py.
MIN_GLIBC="${KUAI_MIN_GLIBC:-}"
REQUIRED_OS="Linux"
REQUIRED_ARCH="x86_64"
MIN_MACOS=""

usage() {
    cat <<'EOF'
Usage: install.sh [--prefix PATH] [-h|--help]

Install the standalone kuai-terminal bundle for manual terminal use.
Does not modify shell profiles, use sudo, access the network, or install services.

Options:
  --prefix PATH   Installation prefix (default: $HOME/.local)
  -h, --help      Show this help message
EOF
}

die() {
    printf 'install.sh: error: %s\n' "$1" >&2
    exit 1
}

checksum() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$@"
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@"
    else
        die 'sha256sum or shasum is required to verify the bundle'
    fi
}

version_ge() {
    # Return 0 if dotted version $1 >= $2, else 1.
    v1=$1
    v2=$2
    old_ifs=$IFS
    IFS=.
    set -- $v1
    a1=${1:-0}
    a2=${2:-0}
    a3=${3:-0}
    set -- $v2
    b1=${1:-0}
    b2=${2:-0}
    b3=${3:-0}
    IFS=$old_ifs

    case "$a1$a2$a3$b1$b2$b3" in
        *[!0-9]*) return 1 ;;
    esac

    if [ "$a1" -ne "$b1" ]; then
        [ "$a1" -gt "$b1" ]
        return $?
    fi
    if [ "$a2" -ne "$b2" ]; then
        [ "$a2" -gt "$b2" ]
        return $?
    fi
    [ "$a3" -ge "$b3" ]
}

check_platform() {
    os_name=$(uname -s 2>/dev/null || true)
    arch_name=$(uname -m 2>/dev/null || true)
    if [ "$os_name" != "$REQUIRED_OS" ] || [ "$arch_name" != "$REQUIRED_ARCH" ]; then
        die "unsupported platform '${os_name:-unknown} ${arch_name:-unknown}'; requires ${REQUIRED_OS} ${REQUIRED_ARCH}"
    fi

    if [ "$REQUIRED_OS" = Darwin ] && [ -n "$MIN_MACOS" ]; then
        macos_version=$(sw_vers -productVersion)
        version_ge "$macos_version" "$MIN_MACOS" || die "macOS $macos_version is older than required minimum $MIN_MACOS"
    fi

    if [ -n "$MIN_GLIBC" ]; then
        if ! command -v getconf >/dev/null 2>&1; then
            die "getconf is required to verify glibc >= ${MIN_GLIBC}"
        fi
        glibc_out=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
        case "$glibc_out" in
            "glibc "*) glibc_ver=${glibc_out#"glibc "} ;;
            *) glibc_ver="" ;;
        esac
        if [ -z "$glibc_ver" ]; then
            die "unsupported C library '${glibc_out:-unknown}'; glibc >= ${MIN_GLIBC} is required"
        fi
        if ! version_ge "$glibc_ver" "$MIN_GLIBC"; then
            die "glibc ${glibc_ver} is older than required minimum ${MIN_GLIBC}"
        fi
    fi
}

verify_bundle() {
    bundle_dir=$1
    [ -f "$bundle_dir/SHA256SUMS" ] && [ -s "$bundle_dir/SHA256SUMS" ] || \
        die "missing or empty SHA256SUMS in bundle directory"
    [ -f "$bundle_dir/VERSION" ] || die "missing VERSION in bundle directory"
    [ -f "$bundle_dir/app/kuai" ] || die "missing app/kuai in bundle directory"

    grep -q '  app/kuai$' "$bundle_dir/SHA256SUMS" || \
        die "SHA256SUMS does not cover app/kuai"
    grep -q '  VERSION$' "$bundle_dir/SHA256SUMS" || \
        die "SHA256SUMS does not cover VERSION"

    if ! (cd "$bundle_dir" && checksum -c SHA256SUMS >/dev/null); then
        die "bundle checksum verification failed; archive may be corrupt"
    fi
}

STAGE_DIR=""
TMP_CURRENT_DIR=""
TMP_BIN_DIR=""

cleanup() {
    # Only remove directories created by mktemp during this invocation.
    if [ -n "$STAGE_DIR" ] && [ -d "$STAGE_DIR" ]; then
        rm -rf -- "$STAGE_DIR"
    fi
    if [ -n "$TMP_CURRENT_DIR" ] && [ -d "$TMP_CURRENT_DIR" ]; then
        rm -rf -- "$TMP_CURRENT_DIR"
    fi
    if [ -n "$TMP_BIN_DIR" ] && [ -d "$TMP_BIN_DIR" ]; then
        rm -rf -- "$TMP_BIN_DIR"
    fi
}

switch_symlink() {
    target=$1
    link_path=$2
    tmp_dir=$3
    name=$(basename -- "$link_path")
    ln -s -- "$target" "$tmp_dir/$name"
    if [ "$REQUIRED_OS" = Darwin ]; then
        # BSD mv -h replaces a destination symlink rather than following it.
        mv -fh -- "$tmp_dir/$name" "$link_path"
    else
        mv -Tf -- "$tmp_dir/$name" "$link_path"
    fi
}

main() {
    prefix="${HOME:-}/.local"
    while [ "$#" -gt 0 ]; do
        case "$1" in
            --prefix)
                [ "$#" -ge 2 ] || die "--prefix requires a path argument"
                prefix=$2
                shift 2
                ;;
            --prefix=*)
                prefix=${1#--prefix=}
                shift
                ;;
            -h|--help)
                usage
                exit 0
                ;;
            *)
                die "unknown option: $1"
                ;;
        esac
    done

    [ -n "$prefix" ] || die "--prefix cannot be empty"
    nl=$(printf '\n_')
    nl=${nl%_}
    case "$prefix" in
        *"$nl"*|*"$(printf '\r')"*) die "--prefix cannot contain newlines" ;;
    esac

    bundle_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

    check_platform
    verify_bundle "$bundle_dir"

    # Resolve prefix to an absolute path only after platform and bundle checks succeed.
    mkdir -p -- "$prefix"
    prefix=$(CDPATH= cd -- "$prefix" && pwd)

    version=$(tr -d '\r\n' < "$bundle_dir/VERSION")
    case "$version" in
        ""|*/*|..|.|*[[:space:]]*)
            die "invalid VERSION value: '$version'"
            ;;
    esac

    share_dir="$prefix/share/kuai-terminal"
    versions_dir="$share_dir/versions"
    target_dir="$versions_dir/$version"
    current_link="$share_dir/current"
    bin_dir="$prefix/bin"
    bin_link="$bin_dir/kuai"
    expected_bin_target="../share/kuai-terminal/current/kuai"

    # Refuse to overwrite an existing binary or symlink not managed by this installer.
    if [ -L "$bin_link" ]; then
        existing_target=$(readlink -- "$bin_link" 2>/dev/null || true)
        case "$existing_target" in
            "../share/kuai-terminal/current/kuai"|"../share/kuai-terminal/versions/"*/kuai|"$prefix/share/kuai-terminal/current/kuai"|"$prefix/share/kuai-terminal/versions/"*/kuai)
                ;;
            *)
                die "refusing to overwrite existing symlink at '$bin_link' (points to '${existing_target:-unknown}'). Uninstall existing package (e.g. 'pipx uninstall kuai-terminal') or choose another --prefix."
                ;;
        esac
    elif [ -e "$bin_link" ]; then
        die "refusing to overwrite existing unmanaged file at '$bin_link'. Uninstall existing package (e.g. 'pipx uninstall kuai-terminal' or 'python3 -m pip uninstall kuai-terminal') or choose another --prefix."
    fi

    if [ -L "$current_link" ]; then
        :
    elif [ -e "$current_link" ]; then
        die "existing '$current_link' is not a symlink; refusing to overwrite"
    fi

    if [ -L "$target_dir" ]; then
        die "existing '$target_dir' is a symlink; refusing to overwrite"
    fi

    trap cleanup EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP

    mkdir -p -- "$versions_dir" "$bin_dir"
    STAGE_DIR=$(mktemp -d "$versions_dir/.kuai-stage.XXXXXX")
    if [ -e "$target_dir" ]; then
        [ -d "$target_dir" ] || die "existing version is not a directory"
        # Published version directories are immutable. Reinstalling identical
        # content is safe; a changed same-version bundle must use a new version.
        (cd "$bundle_dir/app" && find . -type f | while IFS= read -r file; do checksum "$file"; done) > "$STAGE_DIR/checksums"
        if ! (cd "$target_dir" && checksum -c "$STAGE_DIR/checksums" >/dev/null); then
            die "existing version differs; refusing to replace immutable version $version"
        fi
    else
        cp -RPp -- "$bundle_dir/app/." "$STAGE_DIR/"
        chmod 755 -- "$STAGE_DIR/kuai"
        mv -- "$STAGE_DIR" "$target_dir"
        STAGE_DIR=""
    fi

    TMP_CURRENT_DIR=$(mktemp -d "$share_dir/.kuai-link.XXXXXX")
    switch_symlink "versions/$version" "$current_link" "$TMP_CURRENT_DIR"
    rm -rf -- "$TMP_CURRENT_DIR"
    TMP_CURRENT_DIR=""

    TMP_BIN_DIR=$(mktemp -d "$bin_dir/.kuai-link.XXXXXX")
    switch_symlink "$expected_bin_target" "$bin_link" "$TMP_BIN_DIR"
    rm -rf -- "$TMP_BIN_DIR"
    TMP_BIN_DIR=""

    printf 'Installed kuai-terminal %s to %s\n' "$version" "$target_dir"
    printf 'Executable linked at %s -> %s\n' "$bin_link" "$expected_bin_target"
    printf 'Run manually: %s\n' "$bin_link"
}

main "$@"
