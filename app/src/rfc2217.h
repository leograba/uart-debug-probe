#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum com_command {
	BAUD = 1,
	DATA_BITS,
	PARITY,
	STOP_BITS,
	CONTROL,
	LINE_STATE,
	MODEM_STATE,
	SUSPEND,
	RESUME,
	LINE_MASK,
	MODEM_MASK,
	PURGE,
};

struct rfc2217 {
	uint8_t state, verb, sub[6], count;
	bool binary, peer_binary, com, peer_com, paused, dtr, rts;
	uint8_t reply[16];
	size_t length;
};

/* Feed one octet. 1 = forward this byte, 0 = consumed, negative = close.
 * Drain any reply before feeding another octet. */
typedef uint32_t (*serial_control)(unsigned int port, uint8_t command, uint32_t value);
int rfc_feed(struct rfc2217 *r, uint8_t byte, unsigned int port, serial_control control);
size_t rfc_escape(uint8_t *out, const uint8_t *src, size_t len);
bool rfc_ready(const struct rfc2217 *r);
