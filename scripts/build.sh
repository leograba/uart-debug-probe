#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

CLEAN=false
if [[ "${1:-}" == "-c" || "${1:-}" == "--clean" ]]; then
  CLEAN=true
fi

if [[ ! -f "${SCRIPT_DIR}/env.sh" ]]; then
  echo "scripts/env.sh not found; run this script from the repository root." >&2
  exit 1
fi

# shellcheck disable=SC1091
source "${SCRIPT_DIR}/env.sh"

WEST_ARGS=(build -b rpi_pico_w)
if [[ "${CLEAN}" == "true" ]]; then
  WEST_ARGS+=(-p always)
fi
WEST_ARGS+=(app)

echo "west ${WEST_ARGS[*]}"
west "${WEST_ARGS[@]}"

UF2_PATH="${REPO_ROOT}/build/zephyr/zephyr.uf2"
echo "Build finished. UF2 available at: ${UF2_PATH}"
