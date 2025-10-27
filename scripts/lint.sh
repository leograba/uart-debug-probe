#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if ! command -v ruff >/dev/null 2>&1; then
  echo "ruff not found in PATH; install with 'pip install -r scripts/requirements-dev.txt'" >&2
  exit 1
fi

pushd "${REPO_ROOT}" >/dev/null
ruff check scripts
python -m compileall scripts
popd >/dev/null

echo "Lint checks completed successfully."
