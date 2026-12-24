#pragma once
#include <zephyr/kernel.h>

/* A single USB writer per logical channel. Network monitors remain independent. */
enum mux_opcode {
	MUX_HELLO,
	MUX_OPEN,
	MUX_CLOSE,
	MUX_IO,
	MUX_LINE
};
#define MUX_BYTES 256
int mux_start(void);
void mux_disconnect(void);
int mux_exchange(unsigned channel, uint8_t op, uint32_t *value, const uint8_t *input, size_t count,
		 uint8_t *output, size_t *size);
void mux_dtr(bool open);
