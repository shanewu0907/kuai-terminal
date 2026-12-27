#!/usr/bin/env bash
set -euo pipefail
export GNUPGHOME
GNUPGHOME=$(mktemp -d)
trap 'gpgconf --kill all; rm -rf -- "$GNUPGHOME"' EXIT
bash check-key.sh
keyring="$PWD/kuai-archive-keyring.gpg"
cp "$keyring" site/
gpg --batch --import "$keyring"
printf %s "$SUBKEY" | base64 --decode | gpg --batch --import
unset SUBKEY
gpg --batch --with-colons --list-secret-keys | awk -F: -v key="$SIGNER" '
$1=="sec" && $15!="#" { bad=1 }
$1=="ssb" && $15=="+" { check=1 }
$1=="fpr" && check { check=0; if ($10!=key) bad=1; count++ }
END { exit (bad || count!=1) }'
for release in site/dists/*/Release; do
    dir=$(dirname "$release")
    gpg --batch --local-user "$SIGNER!" -o "$dir/InRelease" --clearsign "$release"
    gpg --batch --local-user "$SIGNER!" -o "$release.gpg" --armor --detach-sign "$release"
    gpgv --keyring "$keyring" "$dir/InRelease"
    gpgv --keyring "$keyring" "$release.gpg" "$release"
done
