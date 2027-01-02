#!/usr/bin/env bash
# Run every package manifest generator on made-up checksums.
# usage: test-generators.sh [OUTDIR]
set -euo pipefail

cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
out=${1:-$tmp/out}
mkdir -p "$out"
version=1.2.3
sums=$tmp/SHA256SUMS
hash=$(printf 'a%.0s' {1..64})

for file in {aarch64,x86_64}-apple-darwin.tar.gz {aarch64,x86_64}-unknown-linux-musl.tar.gz \
    {aarch64,x86_64}-pc-windows-msvc.zip; do
    echo "$hash  dotignore-v$version-$file"
done >"$sums"

./homebrew-formula.sh "$version" "$sums" >"$out/dotignore.rb"
./scoop-manifest.sh "$version" "$sums" >"$out/dotignore.json"
./aur-pkgbuild.sh "$version" "$sums" >"$out/PKGBUILD"
./winget-manifests.sh "$version" "$sums" "$out/winget"

jq --exit-status '.architecture | has("64bit") and has("arm64")' "$out/dotignore.json" >/dev/null
bash -n "$out/PKGBUILD"

# usage: refuses COMMAND...
refuses() {
    if "$@" >/dev/null 2>&1; then
        echo "test-generators: should have failed: $*" >&2
        exit 1
    fi
}
: >"$tmp/empty"
cat "$sums" "$sums" >"$tmp/twice"
for bad in "$tmp/empty" "$tmp/twice"; do
    refuses ./homebrew-formula.sh "$version" "$bad"
    refuses ./scoop-manifest.sh "$version" "$bad"
    refuses ./aur-pkgbuild.sh "$version" "$bad"
    refuses ./winget-manifests.sh "$version" "$bad" "$tmp/bad"
done
echo "all generators passed"
