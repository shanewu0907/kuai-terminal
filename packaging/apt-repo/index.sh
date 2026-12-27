#!/usr/bin/env bash
set -euo pipefail
cd site
for pool in pool/*; do
    suite=${pool##*/}
    dist="dists/$suite"
    for arch in amd64 arm64; do
        index="$dist/main/binary-$arch"
        mkdir -p "$index"
        apt-ftparchive packages "$pool/$arch" > "$index/Packages"
        grep -qx 'Package: kuai' "$index/Packages"
        gzip -n -c "$index/Packages" > "$index/Packages.gz"
    done
    apt-ftparchive -o APT::FTPArchive::Release::Origin=Kuai \
        -o APT::FTPArchive::Release::Suite="$suite" \
        -o APT::FTPArchive::Release::Codename="$suite" \
        -o APT::FTPArchive::Release::Components=main \
        -o APT::FTPArchive::Release::Architectures="amd64 arm64" \
        release "$dist" > Release
    mv Release "$dist/"
done
