#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}" )" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

cleanup_twister_out() {
  local exit_code="${1:-0}"
  if [[ -n "${KEEP_TWISTER_OUT:-}" ]]; then
    return
  fi
  if [[ "${exit_code}" -ne 0 ]]; then
    echo "Unit tests failed; retaining twister-out directories for debugging." >&2
    return
  fi
  shopt -s nullglob
  local dirs=("${REPO_ROOT}"/twister-out*)
  shopt -u nullglob
  if [[ ${#dirs[@]} -eq 0 ]]; then
    return
  fi
  echo "Cleaning residual Twister output directories:" >&2
  for dir in "${dirs[@]}"; do
    if [[ -d "${dir}" ]]; then
      rm -rf "${dir}"
      echo "  removed ${dir}" >&2
    fi
  done
}

trap 'cleanup_twister_out $?' EXIT

if [[ -f "${SCRIPT_DIR}/env.sh" ]]; then
  # shellcheck disable=SC1091
  source "${SCRIPT_DIR}/env.sh"
fi

TWISTER_ARGS=("-T" "app/tests/unit" "--inline-logs")
if [[ $# -gt 0 ]]; then
  TWISTER_ARGS+=("$@")
fi

echo "west twister ${TWISTER_ARGS[*]}"
west twister "${TWISTER_ARGS[@]}"

echo "Unit tests completed successfully."
