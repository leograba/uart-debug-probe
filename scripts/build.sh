#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

BOARD="rpi_pico_w"
CLEAN=false
WEST_EXTRA=()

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

WEST_ARGS=(build -b "${BOARD}")
if [[ "${CLEAN}" == "true" ]]; then
  WEST_ARGS+=(-p always)
fi
WEST_ARGS+=(app)
WEST_ARGS+=("${WEST_EXTRA[@]}")

echo "west ${WEST_ARGS[*]}"
west "${WEST_ARGS[@]}"

UF2_PATH="${REPO_ROOT}/build/zephyr/zephyr.uf2"
echo "Build finished. UF2 available at: ${UF2_PATH}"
