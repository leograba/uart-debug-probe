#pragma once
#include <zephyr/drivers/uart.h>

int probe_usb_start(void);
int bridge_init(void);
void bridge_line_changed(const struct device *cdc, bool control);
void bridge_disconnect(void);
bool probe_configured(void);

#define LINK_COUNT 2

enum probe_mode {
	LIVE,
	INTERNAL,
	EXTERNAL
};
struct counters {
	uint32_t tx, rx, overflow, framing, errors, rejected, sessions, discarded;
};

struct snapshot {
	struct counters stats;
	struct uart_config line;
	bool dtr, active;
	enum probe_mode mode;
};

struct snapshot bridge_snapshot(unsigned int index, bool reset);
int bridge_mode(enum probe_mode mode);
int bridge_exchange(unsigned int index);
