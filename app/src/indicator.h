#pragma once

#include <stdbool.h>
#include <stdint.h>

struct indicator_status {
	bool on;
	int result;
	uint32_t pulses;
	uint32_t errors;
};

/* IRQ safe. Notify only on entry to or exit from external loopback. */
void indicator_enable(bool enabled);
struct indicator_status indicator_snapshot(void);

/* Blocking board operations, called only by the indicator thread. */
int indicator_init_off(void);

enum radio_light {
	RADIO_DARK,
	RADIO_JOIN,
	RADIO_RETRY,
	RADIO_IDLE,
	RADIO_BUSY,
};
void indicator_network(enum radio_light light);
int indicator_write(bool on, enum radio_light light);
