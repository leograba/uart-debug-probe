#include <zephyr/kernel.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/sys/byteorder.h>
#include <zephyr/sys/crc.h>
#include <zephyr/sys/ring_buffer.h>
#include "probe.h"
#include "mux.h"

/* One outstanding request. Header: version/direction, op, channel, errno,
 * session (8), counter (4), value (4), length (2), data, IEEE CRC32.
 * SLIP-style delimiters bound recovery on framing errors. */
#define HEADER  22
#define END     0xc0
#define ESC     0xdb
#define MAX_RAW (HEADER + MUX_BYTES + 4)
static const struct device *const dev = DEVICE_DT_GET(DT_NODELABEL(cdc_mux));
static uint8_t frame[MAX_RAW], reply[MAX_RAW];
static uint64_t session;
static uint32_t last;
static bool opened;
static size_t used;
static bool escape, discard;
static int64_t expires;
RING_BUF_DECLARE(tx, 2 * MAX_RAW + 2);
RING_BUF_DECLARE(rx, 2048);
static K_SEM_DEFINE(started, 0, 1);

static void clear_session(void)
{
	session = 0;
	last = 0;
	ring_buf_reset(&tx);
	used = 0;
	escape = false;
	discard = true;
	mux_disconnect();
}

void mux_dtr(bool open)
{
	unsigned key = irq_lock();
	if (!open || !opened) {
		ring_buf_reset(&rx);
		clear_session();
	}
	opened = open;
	irq_unlock(key);
}

static void put(uint8_t byte)
{
	(void)ring_buf_put(&tx, &byte, 1);
}

static void handle(void)
{
	if (used < HEADER + 4 || frame[0] != 1 || frame[3] != 0 ||
	    sys_get_le16(frame + 20) != used - HEADER - 4 ||
	    sys_get_le32(frame + used - 4) != crc32_ieee(frame, used - 4)) {
		return;
	}
	uint64_t nonce = sys_get_le64(frame + 4);
	uint32_t seq = sys_get_le32(frame + 12);
	uint32_t value = sys_get_le32(frame + 16);
	uint8_t op = frame[1];
	if (!nonce || !seq || !ring_buf_is_empty(&tx)) {
		return;
	}
	size_t count = used - HEADER - 4, amount = 0;
	int rc = 0;
	if (op == MUX_HELLO) {
		if (seq != 1 || frame[2] != 0xff || count || session) {
			return;
		}
		session = nonce;
		value = LINK_COUNT;
	} else {
		if (nonce != session || seq != last + 1) {
			return;
		}
		amount = op == MUX_IO ? MIN(value, MUX_BYTES) : 0;
		rc = mux_exchange(frame[2], op, &value, frame + HEADER, count, reply + HEADER,
				  &amount);
		if (rc) {
			amount = 0;
		}
	}
	expires = k_uptime_get() + 5000;
	last = seq;
	memcpy(reply, frame, HEADER);
	reply[0] = 0x81;
	reply[3] = (uint8_t)-rc;
	sys_put_le32(value, reply + 16);
	sys_put_le16(amount, reply + 20);
	sys_put_le32(crc32_ieee(reply, HEADER + amount), reply + HEADER + amount);
	put(END);
	for (size_t i = 0; i < HEADER + amount + 4; i++) {
		uint8_t b = reply[i];
		if (b == END || b == ESC) {
			put(ESC);
			b = b == END ? 0xdc : 0xdd;
		}
		put(b);
	}
	put(END);
	uart_irq_tx_enable(dev);
}

static void receive(uint8_t b)
{
	if (b == END) {
		if (!discard && !escape && used) {
			handle();
		}
		used = 0;
		discard = escape = false;
	} else if (!discard) {
		if (escape) {
			if (b != 0xdc && b != 0xdd) {
				discard = true;
				return;
			}
			b = b == 0xdc ? END : ESC;
			escape = false;
		} else if (b == ESC) {
			escape = true;
			return;
		}
		if (used == sizeof(frame)) {
			discard = true;
		} else {
			frame[used++] = b;
		}
	}
}

static K_SEM_DEFINE(wake, 0, 1);
static void irq(const struct device *port, void *unused)
{
	ARG_UNUSED(unused);
	unsigned key = irq_lock();
	uart_irq_update(port);
	if (uart_irq_rx_ready(port)) {
		uint8_t buf[64];
		int n = uart_fifo_read(port, buf, sizeof(buf));
		if (n > 0 && opened) {
			if (ring_buf_put(&rx, buf, n) != n) {
				ring_buf_reset(&rx);
				clear_session();
			}
			k_sem_give(&wake);
		}
	}
	if (uart_irq_tx_ready(port)) {
		uint8_t *data;
		uint32_t n = MIN(ring_buf_get_ptr(&tx, &data, 0), 256);
		int sent = n ? uart_fifo_fill(port, data, n) : 0;
		if (sent > 0) {
			ring_buf_consume(&tx, sent);
		}
		if (ring_buf_is_empty(&tx)) {
			uart_irq_tx_disable(port);
		}
	}
	irq_unlock(key);
}

static void worker(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	k_sem_take(&started, K_FOREVER);
	for (;;) {
		k_sem_take(&wake, K_MSEC(100));
		unsigned key = irq_lock();
		if (session && k_uptime_get() >= expires) {
			clear_session();
		}
		uint8_t byte;
		for (unsigned i = 0; i < 64 && ring_buf_get(&rx, &byte, 1); i++) {
			if (opened) {
				receive(byte);
			}
		}
		bool more = !ring_buf_is_empty(&rx);
		irq_unlock(key);
		if (more) {
			k_sem_give(&wake);
		}
	}
}
K_THREAD_DEFINE(mux_worker, 3072, worker, NULL, NULL, NULL, 4, 0, 0);

int mux_start(void)
{
	if (!device_is_ready(dev) || uart_irq_callback_user_data_set(dev, irq, NULL)) {
		return -ENODEV;
	}
	uart_irq_rx_enable(dev);
	k_sem_give(&started);
	return 0;
}
