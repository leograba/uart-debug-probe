#pragma once
#include <stdbool.h>
#include <stdint.h>

#define CONTROL_REQUEST 56
#define CONTROL_REPLY   44
void control_frame(const uint8_t *in, bool wireless, uint8_t *out);
