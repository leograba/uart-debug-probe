#!/usr/bin/env bash

# Source this file from the workspace root to configure Zephyr toolchain paths
# and activate the project virtual environment:
#
#   source scripts/env.sh
#

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR="${HOME}/.local/opt/zephyr-sdk-0.17.4"

if [ -d "${REPO_ROOT}/.venv" ]; then
  # shellcheck source=/dev/null
  source "${REPO_ROOT}/.venv/bin/activate"
fi

echo "Environment configured:"
echo "  ZEPHYR_TOOLCHAIN_VARIANT=${ZEPHYR_TOOLCHAIN_VARIANT}"
echo "  ZEPHYR_SDK_INSTALL_DIR=${ZEPHYR_SDK_INSTALL_DIR}"
if [ -n "${VIRTUAL_ENV:-}" ]; then
  echo "  VIRTUAL_ENV=${VIRTUAL_ENV}"
fi
