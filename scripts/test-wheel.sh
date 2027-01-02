#!/usr/bin/env bash
# Install the one wheel or sdist in a directory and check that ign works.
# On Linux with Docker, wheels are also tried on Debian and Alpine.
# usage: test-wheel.sh DIR
set -euo pipefail

files=("${1:?usage: test-wheel.sh DIR}"/*)
if [[ ${#files[@]} != 1 || ! -f ${files[0]} ]]; then
    echo "test-wheel: expected one file in $1" >&2
    exit 1
fi
package=${files[0]}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

python=python3
bin=$tmp/venv/bin
if [[ ${RUNNER_OS-} == Windows ]]; then
    python=python
    bin=$tmp/venv/Scripts
fi
"$python" -m venv "$tmp/venv"
"$bin/python" -m pip install --quiet --disable-pip-version-check "$package"
"$bin/ign" --version
"$bin/ign" --offline add -p python | grep __pycache__/ >/dev/null

if [[ $(uname -s) == Linux && $package == *.whl ]]; then
    for image in python:3.13-slim python:3.13-alpine; do
        docker run --rm --volume "$(realpath "$package"):/dist/${package##*/}:ro" "$image" sh -euc '
            pip install --quiet --root-user-action=ignore --disable-pip-version-check /dist/*.whl
            ign --version
            ign --offline add -p python | grep __pycache__/ >/dev/null'
    done
fi
