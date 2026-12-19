#include "transport.h"

void transport_init(struct transport *t)
{
	*t = (struct transport){0};
	ring_buf_init(&t->to_uart, sizeof(t->tx), t->tx);
	ring_buf_init(&t->to_host, sizeof(t->rx), t->rx);
}

bool transport_claim(struct transport *t)
{
	if ((t->dtr && !t->usb_denied) || t->remote || t->active) {
		return false;
	}
	t->remote = true;
	return true;
}

bool transport_dtr(struct transport *t, bool open)
{
	bool started = open && !t->dtr && !t->remote && !t->usb_denied;
	/* A busy USB open must close and reopen to claim the UART. */
	t->usb_denied = open && (t->remote || t->usb_denied);
	t->dtr = open;
	if (!open && !t->remote) {
		transport_stop(t);
	}
	return started;
}

bool transport_resume(struct transport *t)
{
	if (!t->throttled || ring_buf_space_get(&t->to_uart) < CHUNK) {
		return false;
	}
	t->throttled = false;
	return true;
}

void transport_stop(struct transport *t)
{
	t->discarded += ring_buf_size_get(&t->to_uart) + ring_buf_size_get(&t->to_host);
	t->active = false;
	t->throttled = false;
	ring_buf_reset(&t->to_uart);
	ring_buf_reset(&t->to_host);
}

bool valid_line(const struct uart_config *cfg)
{
	/* Reject B0 and extreme divisors before entering the PL011 driver. */
	return cfg->baudrate >= 300 && cfg->baudrate <= 3000000 &&
	       cfg->parity <= UART_CFG_PARITY_EVEN &&
	       (cfg->stop_bits == UART_CFG_STOP_BITS_1 || cfg->stop_bits == UART_CFG_STOP_BITS_2) &&
	       cfg->data_bits <= UART_CFG_DATA_BITS_8 && cfg->flow_ctrl == UART_CFG_FLOW_CTRL_NONE;
}

bool same_line(const struct uart_config *a, const struct uart_config *b)
{
	return a->baudrate == b->baudrate && a->data_bits == b->data_bits &&
	       a->parity == b->parity && a->stop_bits == b->stop_bits &&
	       a->flow_ctrl == b->flow_ctrl;
}

/* The writer borrows a contiguous prefix. Only accepted bytes leave the queue. */
int transfer(struct ring_buf *queue, int (*write)(void *, const uint8_t *, int), void *ctx)
{
	uint8_t *src;
	int count = MIN(ring_buf_get_ptr(queue, &src, 0), CHUNK);

	if (count == 0) {
		return 0;
	}
	int accepted = write(ctx, src, count);
	if (accepted > count) {
		return -EIO;
	}
	if (accepted > 0) {
		ring_buf_consume(queue, accepted);
	}
	return accepted;
}
