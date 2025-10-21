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
CDC_PORT="${CDC_PORT:-}"
if [[ -z "${CDC_PORT}" ]]; then
  CDC_PORT="$(ls /dev/ttyACM* 2>/dev/null | head -n1 || true)"
fi

if [[ -n "${CDC_PORT}" ]]; then
  echo "Triggering BOOTSEL mode via ${CDC_PORT} (1200 baud)..."
  python3 - <<'PY' "${CDC_PORT}"
import sys
import time

port = sys.argv[1]

try:
    import serial  # type: ignore
except ImportError as exc:
    print(f"pyserial not available: {exc}", file=sys.stderr)
    sys.exit(0)

try:
    with serial.Serial(port, 1200, timeout=1, write_timeout=1) as ser:
        ser.dtr = False
        ser.flush()
    time.sleep(0.25)
    print("1200 baud touch complete.")
except Exception as exc:
    print(f"Warning: failed to toggle 1200 baud on {port}: {exc}", file=sys.stderr)
PY
else
  echo "No CDC ACM device detected. If the board runs non-USB firmware, press BOOTSEL manually."
fi

echo "Waiting for BOOTSEL mass-storage device at ${MOUNT_DIR}..."
for attempt in $(seq 1 120); do
  if [[ -d "${MOUNT_DIR}" ]]; then
    break
  fi
  sleep 0.5
done

if [[ ! -d "${MOUNT_DIR}" ]]; then
  echo "Timed out waiting for ${MOUNT_DIR}. Press and hold BOOTSEL on the Pico W, then tap RESET." >&2
  exit 1
fi

echo "Mounted device detected. Copying UF2..."
cp "${UF2_PATH}" "${MOUNT_DIR}/"
sync

echo "Waiting for device to reboot..."
for attempt in $(seq 1 60); do
  if [[ ! -d "${MOUNT_DIR}" ]]; then
    break
  fi
  sleep 0.5
done

echo "Waiting for CDC ACM device to re-enumerate..."
for attempt in $(seq 1 120); do
  NEW_PORT="$(ls /dev/ttyACM* 2>/dev/null | head -n1 || true)"
  if [[ -n "${NEW_PORT}" ]]; then
    echo "Board is back on ${NEW_PORT}"
    exit 0
  fi
  sleep 0.5
done

echo "Flash completed, but CDC ACM device not detected yet." >&2
exit 1
