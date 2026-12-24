#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "channels.h"
#include "sequence.h"

/* Board wiring in enum fixture_line order. Keep all physical pin numbers
 * private to the output layer. The S3 boot UART stays off this harness. */
#if LINK_COUNT == 3
static const uint8_t target_pins[][4] = {{4, 5, 6, 7}, {8, 9, 10, 11}, {12, 1, 2, 21}};
#else
static const uint8_t target_pins[][4] = {{2, 3, 4, 5}, {10, 11, 12, 13}};
#endif
_Static_assert(sizeof(target_pins) / sizeof(target_pins[0]) == LINK_COUNT, "target count");

/* Configure a floating input, or preload the level before enabling drive.
 * These routines are also used by timer interrupts and must never sleep. */
void output_float(unsigned pin);
void output_drive(unsigned pin, bool level);
