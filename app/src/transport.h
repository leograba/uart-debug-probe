#pragma once

#include <zephyr/drivers/uart.h>
#include <zephyr/sys/ring_buffer.h>

#define QUEUE_BYTES 2048
#define CHUNK       64

struct transport {
	struct ring_buf to_uart;
	struct ring_buf to_host;
	uint8_t tx[QUEUE_BYTES];
	uint8_t rx[QUEUE_BYTES];
	uint32_t discarded;
	bool remote;
	bool dtr;
	bool usb_denied;
	bool active;
	bool throttled;
};

void transport_init(struct transport *t);
bool transport_dtr(struct transport *t, bool open);
bool transport_claim(struct transport *t);
bool transport_resume(struct transport *t);
void transport_stop(struct transport *t);
bool valid_line(const struct uart_config *cfg);
bool same_line(const struct uart_config *a, const struct uart_config *b);
int transfer(struct ring_buf *queue, int (*write)(void *, const uint8_t *, int), void *ctx);
