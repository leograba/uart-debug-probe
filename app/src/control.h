#pragma once
#include <stdbool.h>
#include <stdint.h>

#define CONTROL_REQUEST 40
#define CONTROL_REPLY   36
void control_frame(const uint8_t *in, bool wireless, uint8_t *out);
