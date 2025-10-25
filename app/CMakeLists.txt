cmake_minimum_required(VERSION 3.20.0)

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(uart_debug_probe)

target_sources(app PRIVATE
  src/main.c
  src/hello_message.c
  src/loopback_cmd_parser.c
  src/bridge_state.c
  src/uart_bridge.c
  src/usb_device.c
)

target_include_directories(app PRIVATE include)
