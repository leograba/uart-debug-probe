#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
E2E_DIR="${REPO_ROOT}/e2e-tests"
PYTHON_BIN="${PYTHON:-python3}"

usage() {
  cat <<'USAGE'
Usage: ${0##*/} [options]

Runs the end-to-end validation suite (console, loopback, bridges).

Options:
  -h, --help            Show this help text and exit.

Environment overrides:
  E2E_CONSOLE_ARGS      Extra arguments (quoted) passed to test_console.py
  E2E_LOOPBACK_ARGS     Extra arguments (quoted) passed to test_loopback.py
  E2E_BRIDGE_ARGS       Extra arguments (quoted) passed to test_uart_bridges.py
  PYTHON                Python interpreter to invoke (default: python3)
USAGE
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
  shift
done

if [[ ! -d "${E2E_DIR}" ]]; then
  echo "error: expected directory ${E2E_DIR} to exist" >&2
  exit 1
fi

if [[ -f "${SCRIPT_DIR}/env.sh" ]]; then
  # shellcheck disable=SC1091
  source "${SCRIPT_DIR}/env.sh"
fi

# shellcheck disable=SC2206
CONSOLE_ARGS=(${E2E_CONSOLE_ARGS:-})
# shellcheck disable=SC2206
LOOPBACK_ARGS=(${E2E_LOOPBACK_ARGS:-})
# shellcheck disable=SC2206
BRIDGE_ARGS=(${E2E_BRIDGE_ARGS:-})

run_test() {
  local label="$1"
  shift
  echo "==> ${label}"
  "${PYTHON_BIN}" "$@"
  echo "${label} completed"
}

run_test "Console smoke" "${E2E_DIR}/test_console.py" "${CONSOLE_ARGS[@]}"
run_test "Loopback diagnostics" "${E2E_DIR}/test_loopback.py" "${LOOPBACK_ARGS[@]}"
run_test "UART bridge validation" "${E2E_DIR}/test_uart_bridges.py" "${BRIDGE_ARGS[@]}"

echo "All end-to-end tests passed."
