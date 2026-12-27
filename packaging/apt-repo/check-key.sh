#!/usr/bin/env bash
set -euo pipefail
[[ $SIGNER =~ ^[0-9A-F]{40}$ ]]
gpg --batch --with-colons --show-keys kuai-archive-keyring.gpg |
awk -F: -v key="$SIGNER" -v now="$(date +%s)" '
$1 == "pub" || $1 == "sub" { type=$1; expiry=$7; caps=$12; validity=$2 }
$1 == "fpr" && (type == "pub" || $10 == key) {
    if (type == "sub" && caps ~ /s/ && $10 == key) found=1
    if (validity ~ /[red]/ || (type == "sub" && !expiry) || (expiry && expiry <= now)) bad=1
    if (expiry && expiry < now+60*86400) {
        print "::warning::Rotate APT key before " strftime("%Y-%m-%d",expiry)
        if (expiry < now+30*86400) bad=1
    }
}
END { if (!found || bad) { print "::error::Check signing subkey and expiry immediately"; exit 1 } }'
