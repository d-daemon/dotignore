#!/usr/bin/env bash
# Write the WinGet manifests for a release to a directory.
# usage: winget-manifests.sh VERSION SHA256SUMS OUTDIR
set -euo pipefail

version=${1:?usage: winget-manifests.sh VERSION SHA256SUMS OUTDIR}
sums=${2:?usage: winget-manifests.sh VERSION SHA256SUMS OUTDIR}
out=${3:?usage: winget-manifests.sh VERSION SHA256SUMS OUTDIR}
repo=https://github.com/d-daemon/dotignore
id=d-daemon.dotignore
schema=1.10.0
checksum=$(dirname "$0")/checksum.sh

# The installer entry for one architecture.
installer() {
    local name="dotignore-v$version-$2" sum
    sum=$("$checksum" "$sums" "$name.zip") || return
    cat <<ENTRY
- Architecture: $1
  NestedInstallerFiles:
  - RelativeFilePath: $name\\ign.exe
    PortableCommandAlias: ign
  InstallerUrl: $repo/releases/download/v$version/$name.zip
  InstallerSha256: $(tr '[:lower:]' '[:upper:]' <<<"$sum")
ENTRY
}

x64=$(installer x64 x86_64-pc-windows-msvc)
arm64=$(installer arm64 aarch64-pc-windows-msvc)

mkdir -p "$out"

cat >"$out/$id.yaml" <<MANIFEST
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
MANIFEST

cat >"$out/$id.installer.yaml" <<MANIFEST
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
InstallerType: zip
NestedInstallerType: portable
Commands:
- ign
Installers:
$x64
$arm64
ManifestType: installer
ManifestVersion: $schema
MANIFEST

cat >"$out/$id.locale.en-US.yaml" <<MANIFEST
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: d-daemon
PublisherUrl: https://github.com/d-daemon
PublisherSupportUrl: $repo/issues
PackageName: dotignore
PackageUrl: https://d-daemon.github.io/dotignore/
License: MIT OR Apache-2.0
LicenseUrl: $repo#license
ShortDescription: Create and manage .gitignore and other ignore files from ready-made templates
Moniker: dotignore
Tags:
- cli
- git
- gitignore
- templates
ReleaseNotesUrl: $repo/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $schema
MANIFEST
