cmake_minimum_required(VERSION 3.20.0)

find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(uart_debug_probe_loopback_cmd_parser_test)

target_sources(app PRIVATE
  src/main.c
  ../../../src/loopback_cmd_parser.c
)

target_include_directories(app PRIVATE ../../../include)
