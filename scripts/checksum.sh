#!/usr/bin/env bash
# Print the checksum of a release file, or fail if it is not listed exactly once.
# usage: checksum.sh SHA256SUMS FILE
set -euo pipefail

sums=${1:?usage: checksum.sh SHA256SUMS FILE}
file=${2:?usage: checksum.sh SHA256SUMS FILE}

sum=$(awk -v f="$file" '$2 == f { print $1 }' "$sums")
if [[ ! $sum =~ ^[0-9a-f]{64}$ ]]; then
    echo "checksum: no single checksum for $file in $sums" >&2
    exit 1
fi
printf '%s\n' "$sum"
