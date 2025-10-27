#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

TARGET_DIRS=("${REPO_ROOT}/scripts")
if [[ -d "${REPO_ROOT}/e2e-tests" ]]; then
  TARGET_DIRS+=("${REPO_ROOT}/e2e-tests")
fi

if command -v ruff >/dev/null 2>&1; then
  LINT_STATUS=0
  if ! ruff check "${TARGET_DIRS[@]}"; then
    LINT_STATUS=$?
  fi
else
  echo "warning: ruff not found in PATH; skipping Ruff checks" >&2
  echo "         install with 'pip install -r scripts/requirements-dev.txt' when network access is available." >&2
  LINT_STATUS=0
fi

for target in "${TARGET_DIRS[@]}"; do
  python -m compileall "${target}"
done

if [[ "${LINT_STATUS}" -ne 0 ]]; then
  exit "${LINT_STATUS}"
fi

echo "Lint checks completed successfully."
