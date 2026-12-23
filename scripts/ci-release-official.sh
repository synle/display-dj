#!/usr/bin/env bash
set -euo pipefail

if (($# != 0)); then
  printf '%s\n' 'This script uses the official release workflow defaults and accepts no arguments.' >&2
  exit 2
fi

exec gh workflow run .github/workflows/release-official.yml
