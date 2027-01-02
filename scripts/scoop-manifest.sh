#!/usr/bin/env bash
# Print the Scoop manifest for a release.
# usage: scoop-manifest.sh VERSION SHA256SUMS
set -euo pipefail

version=${1:?usage: scoop-manifest.sh VERSION SHA256SUMS}
sums=${2:?usage: scoop-manifest.sh VERSION SHA256SUMS}
repo=https://github.com/d-daemon/dotignore
checksum=$(dirname "$0")/checksum.sh

x64=dotignore-v$version-x86_64-pc-windows-msvc
arm64=dotignore-v$version-aarch64-pc-windows-msvc
x64_sum=$("$checksum" "$sums" "$x64.zip")
arm64_sum=$("$checksum" "$sums" "$arm64.zip")

# Scoop fills in $version and $baseurl itself.
cat <<MANIFEST
{
    "version": "$version",
    "description": "Create and manage .gitignore and other ignore files from ready-made templates",
    "homepage": "https://d-daemon.github.io/dotignore/",
    "license": "MIT|Apache-2.0",
    "architecture": {
        "64bit": {
            "url": "$repo/releases/download/v$version/$x64.zip",
            "hash": "$x64_sum",
            "extract_dir": "$x64"
        },
        "arm64": {
            "url": "$repo/releases/download/v$version/$arm64.zip",
            "hash": "$arm64_sum",
            "extract_dir": "$arm64"
        }
    },
    "bin": "ign.exe",
    "checkver": {
        "github": "$repo"
    },
    "autoupdate": {
        "architecture": {
            "64bit": {
                "url": "$repo/releases/download/v\$version/dotignore-v\$version-x86_64-pc-windows-msvc.zip",
                "extract_dir": "dotignore-v\$version-x86_64-pc-windows-msvc"
            },
            "arm64": {
                "url": "$repo/releases/download/v\$version/dotignore-v\$version-aarch64-pc-windows-msvc.zip",
                "extract_dir": "dotignore-v\$version-aarch64-pc-windows-msvc"
            }
        },
        "hash": {
            "url": "\$baseurl/SHA256SUMS"
        }
    }
}
MANIFEST
