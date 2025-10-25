#!/usr/bin/env bash

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

UF2_PATH="${1:-${REPO_ROOT}/build/zephyr/zephyr.uf2}"
MOUNT_DIR="${MOUNT_DIR:-/media/${USER}/RPI-RP2}"

if [[ ! -f "${UF2_PATH}" ]]; then
  echo "UF2 image not found at ${UF2_PATH}" >&2
  echo "Build it first: west build -b rpi_pico_w -p always app" >&2
  exit 1
fi

echo "Preparing to flash ${UF2_PATH}"

# Try to trigger BOOTSEL via 1200 baud touch if a CDC device is available.

echo "Waiting for BOOTSEL mass-storage device at ${MOUNT_DIR}..."
for attempt in $(seq 1 120); do
  if [[ -d "${MOUNT_DIR}" ]]; then
    break
  fi
  remaining=$((120 - attempt))
  printf "\rAttempt %3d/%3d (remaining: %3d)..." "$attempt" 120 "$remaining"
  sleep 0.5
done
echo

if [[ ! -d "${MOUNT_DIR}" ]]; then
  echo "Timed out waiting for ${MOUNT_DIR}. Press and hold BOOTSEL on the Pico W, then tap RESET." >&2
  exit 1
fi

echo "Mounted device detected. Copying UF2..."
sleep 3
cp "${UF2_PATH}" "${MOUNT_DIR}/"
sync

echo "Waiting for device to reboot..."
for attempt in $(seq 1 60); do
  if [[ ! -d "${MOUNT_DIR}" ]]; then
    break
  fi
  sleep 0.5
done

echo "Flash completed"
exit 0
