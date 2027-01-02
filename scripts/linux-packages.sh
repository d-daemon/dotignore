#!/usr/bin/env bash
# Build .deb and .rpm packages from the Linux release archives. Needs nfpm.
# usage: linux-packages.sh VERSION ARCHIVE_DIR OUTDIR
set -euo pipefail

version=${1:?usage: linux-packages.sh VERSION ARCHIVE_DIR OUTDIR}
archives=${2:?usage: linux-packages.sh VERSION ARCHIVE_DIR OUTDIR}
out=${3:?usage: linux-packages.sh VERSION ARCHIVE_DIR OUTDIR}
config=$(dirname "$0")/../packaging/nfpm.yaml

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

for arch in x86_64 aarch64; do
    tar -xzf "$archives/dotignore-v$version-$arch-unknown-linux-musl.tar.gz" -C "$tmp"
done
unpacked() { printf '%s/dotignore-v%s-%s-unknown-linux-musl' "$tmp" "$version" "$1"; }

# The same for both architectures, so made by the binary that runs here.
host=$(uname -m)
if [[ $host == arm64 ]]; then host=aarch64; fi
ign=$(unpacked "$host")/ign

for arch in x86_64 aarch64; do
    from=$(unpacked "$arch")
    root=$tmp/root-$arch
    share=$root/usr/share
    mkdir -p "$root/usr/bin" "$share/man/man1" "$share/doc/dotignore" \
        "$share/bash-completion/completions" "$share/zsh/site-functions" \
        "$share/fish/vendor_completions.d"
    cp "$from/ign" "$root/usr/bin/ign"
    cp "$from"/{LICENSE-MIT,LICENSE-APACHE,THIRD-PARTY-LICENSES} "$share/doc/dotignore/"
    "$ign" completions bash >"$share/bash-completion/completions/ign"
    "$ign" completions zsh >"$share/zsh/site-functions/_ign"
    "$ign" completions fish >"$share/fish/vendor_completions.d/ign.fish"
    "$ign" man "$share/man/man1"
    gzip -9n "$share"/man/man1/*.1
    find "$root" -type d -exec chmod 755 {} +
    find "$root" -type f -exec chmod 644 {} +
    chmod 755 "$root/usr/bin/ign"

    case $arch in
        x86_64) goarch=amd64 ;;
        aarch64) goarch=arm64 ;;
    esac
    for format in deb rpm; do
        # Named here: the default for a pre-release has a "~", which GitHub replaces.
        PACKAGE_ARCH=$goarch PACKAGE_VERSION=$version PACKAGE_ROOT=$root \
            nfpm package --config "$config" --packager "$format" \
            --target "$out/dotignore-v$version-linux-$arch.$format"
    done
done
