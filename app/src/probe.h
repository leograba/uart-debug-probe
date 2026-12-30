#pragma once
#include <zephyr/drivers/uart.h>

bool probe_recovered(void);
void probe_restart(bool bootsel);
int probe_usb_start(void);
void wireless_start(void);
void pulse_release_all(void);
bool bridge_pulse_begin(void);
void bridge_pulse_end(void);
int pulse_start(unsigned int line);
int bridge_init(void);
void bridge_line_changed(const struct device *cdc, bool control);
void bridge_disconnect(void);
bool probe_configured(void);
bool probe_usb_seen(void);

#include "channels.h"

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
	bool dtr, active, remote, observing;
	uint32_t observer_drops;
	enum probe_mode mode;
};

struct snapshot bridge_snapshot(unsigned int index, bool reset);
int bridge_mode(enum probe_mode mode);
int bridge_exchange(unsigned int index);

int bridge_acquire(unsigned int index, bool observer);
void bridge_release(unsigned int index, bool observer);
bool bridge_owned(unsigned int index, bool observer);
int bridge_write(unsigned int index, const uint8_t *bytes, size_t len);
int bridge_read(unsigned int index, bool observer, uint8_t *bytes, size_t len);
uint32_t bridge_control(unsigned int index, uint8_t command, uint32_t value);

bool bridge_storage_begin(void);
void bridge_storage_end(void);

void radio_wake_start(void);
uint32_t radio_notifications(void);

#if LINK_COUNT == 3
int bridge_record(unsigned int index, bool enable);
unsigned int bridge_recording(void);
void bridge_scrub(unsigned int index);
struct boundaries {
	uint16_t at[16];
	unsigned int count;
};
size_t bridge_drain(unsigned int index, uint8_t *bytes, size_t size, bool *lost, bool *gap,
		    struct boundaries *out);
#endif
