#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

BOARD="rpi_pico_w"
CLEAN=false
WEST_EXTRA=()

cleanup_twister_out() {
  local exit_code="${1:-0}"
  if [[ -n "${KEEP_TWISTER_OUT:-}" ]]; then
    return
  fi
  if [[ "${exit_code}" -ne 0 ]]; then
    # Preserve artifacts for debugging on failure.
    return
  fi
  shopt -s nullglob
  local dirs=("${REPO_ROOT}"/twister-out*)
  shopt -u nullglob
  if [[ ${#dirs[@]} -eq 0 ]]; then
    return
  fi
  echo "Cleaning residual Twister output directories:"
  for dir in "${dirs[@]}"; do
    if [[ -d "${dir}" ]]; then
      rm -rf "${dir}"
      echo "  removed ${dir}"
    fi
  done
}

trap 'cleanup_twister_out $?' EXIT

board_exists() {
  local name="$1"
  local board_list board
  board_list="$(west boards --format='{name}' 2>/dev/null || true)"
  while IFS= read -r board; do
    if [[ "${board}" == "${name}" ]]; then
      return 0
    fi
  done <<< "${board_list}"
  return 1
}

usage() {
  cat <<EOF
Usage: ${0##*/} [--board <name>] [--clean] [-- <extra west build args>]

Options:
  --board <name>   Build for a different Zephyr board (default: ${BOARD})
  -c, --clean      Pristine build (adds '-p always')
  --               Everything after this is passed through to 'west build'
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -c|--clean)
      CLEAN=true
      shift
      ;;
    --board)
      if [[ $# -lt 2 ]]; then
        echo "error: --board requires an argument" >&2
        usage
        exit 1
      fi
      BOARD="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      WEST_EXTRA+=("$@")
      break
      ;;
    *)
      WEST_EXTRA+=("$1")
      shift
      ;;
  esac
done

if [[ ! -f "${SCRIPT_DIR}/env.sh" ]]; then
  echo "scripts/env.sh not found; run this script from the repository root." >&2
  exit 1
fi

# shellcheck disable=SC1091
source "${SCRIPT_DIR}/env.sh"

if ! board_exists "${BOARD}"; then
  echo "warning: board '${BOARD}' not found in current Zephyr installation." >&2
  if board_exists "rpi_pico"; then
    BOARD="rpi_pico"
    echo "         falling back to '${BOARD}'." >&2
    if [[ -f "${REPO_ROOT}/app/boards/rpi_pico_w.overlay" ]]; then
      WEST_EXTRA+=("-DDTC_OVERLAY_FILE=${REPO_ROOT}/app/boards/rpi_pico_w.overlay")
      echo "         applying overlay ${REPO_ROOT}/app/boards/rpi_pico_w.overlay" >&2
    fi
  else
    echo "error: neither '${BOARD}' nor fallback board 'rpi_pico' is available." >&2
    exit 1
  fi
fi

WEST_ARGS=(build -b "${BOARD}")
if [[ "${CLEAN}" == "true" ]]; then
  WEST_ARGS+=(-p always)
fi
WEST_ARGS+=(app)
WEST_ARGS+=("${WEST_EXTRA[@]}")

echo "west ${WEST_ARGS[*]}"
if west "${WEST_ARGS[@]}"; then
  UF2_PATH="${REPO_ROOT}/build/zephyr/zephyr.uf2"
  echo "Build finished. UF2 available at: ${UF2_PATH}"
else
  status=$?
  echo "west build failed (exit code ${status})." >&2
  exit "${status}"
fi
