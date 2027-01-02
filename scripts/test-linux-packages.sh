#!/usr/bin/env bash
# Install, run and remove the .deb and .rpm for this architecture. Needs Docker.
# usage: test-linux-packages.sh DIR
set -euo pipefail

dir=$(realpath "${1:?usage: test-linux-packages.sh DIR}")
arch=$(uname -m)
if [[ $arch == arm64 ]]; then arch=aarch64; fi

# usage: try IMAGE FORMAT INSTALL REMOVE
try() {
    local packages=("$dir"/dotignore-v*-linux-"$arch.$2")
    # The commands are ours, and expand inside the container.
    # shellcheck disable=SC2016
    docker run --rm --volume "${packages[0]}:/tmp/dotignore.$2:ro" \
        --env INSTALL="$3" --env REMOVE="$4" "$1" sh -euc '
        eval "$INSTALL"
        ign --version
        ign --offline add -p python | grep __pycache__/ >/dev/null
        test -s /usr/share/bash-completion/completions/ign
        eval "$REMOVE"
        test ! -e /usr/bin/ign'
}

try debian:stable-slim deb "dpkg -i /tmp/dotignore.deb" "dpkg -r dotignore"
try fedora:latest rpm "dnf install -yq /tmp/dotignore.rpm" "dnf remove -yq dotignore"
echo "the packages install, run and uninstall"
