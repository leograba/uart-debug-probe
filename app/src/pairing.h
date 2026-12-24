#pragma once
#include <stdint.h>

#include "channels.h"
#define KEY_BYTES 32

/* USB wire format and versioned NVS record. Byte fields only, no padding. */
struct profile {
	uint8_t version, ssid_len, pass_len;
	uint8_t ssid[32], pass[63];
	uint8_t keys[ENDPOINTS][KEY_BYTES];
	uint8_t seed[48];
};

const uint8_t *pairing_control_key(void);
int pairing_load(struct profile *profile);
int pairing_forget(void);
