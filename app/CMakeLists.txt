cmake_minimum_required(VERSION 3.20.0)
set(CMAKE_POLICY_DEFAULT_CMP0225 NEW)
find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(uart_debug_probe)

if(CONFIG_BOARD_TARGET STREQUAL "rpi_pico/rp2040/w")
  target_include_directories(app PRIVATE platform/rp2040)
  target_sources(app PRIVATE src/main.c src/indicator_gpio.c src/radio_wake.c
                             platform/rp2040/outputs.c)
elseif(CONFIG_BOARD_TARGET STREQUAL "esp32s3_devkitc/esp32s3/procpu")
  target_include_directories(app PRIVATE platform/esp32s3)
  target_sources(app PRIVATE platform/esp32s3/main.c platform/esp32s3/indicator.c
                             platform/esp32s3/outputs.c platform/esp32s3/mux.c src/capture.c)
else()
  message(FATAL_ERROR "Unsupported controller: ${CONFIG_BOARD_TARGET}")
endif()

set(PROBE_REVISION "local" CACHE STRING "Firmware source revision")
target_compile_definitions(app PRIVATE PROBE_REVISION="${PROBE_REVISION}")
target_compile_options(app PRIVATE -Wall -Werror -fanalyzer)
target_sources(app PRIVATE src/usb.c src/bridge.c src/transport.c src/console.c
                           src/indicator.c)
target_include_directories(app PRIVATE src)
target_sources(app PRIVATE src/pairing.c src/pulse.c src/sequence.c src/fixture.c src/control.c)
target_include_directories(app PRIVATE
  ${ZEPHYR_TF_PSA_CRYPTO_MODULE_DIR}/drivers/builtin/include)
target_sources(app PRIVATE src/rfc2217.c)
target_sources(app PRIVATE src/server.c src/wireless.c)
