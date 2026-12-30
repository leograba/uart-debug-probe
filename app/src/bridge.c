#include <zephyr/kernel.h>
#include "board_uart.h"
#include "indicator.h"
#include "probe.h"
#include "fixture.h"
#include "rfc2217.h"
#include "transport.h"
#include "mux.h"

/* One core. State changes, queue operations and FIFO kicks share the IRQ lock.
 * No sleeps, shell output or unbounded waits inside these critical sections.
 */
BUILD_ASSERT(!IS_ENABLED(CONFIG_SMP));

struct link {
	const struct device *cdc;
	const struct device *uart;
	board_uart_t *hw;

	struct transport io;
	struct ring_buf monitor;
	uint8_t copy[1024];
	bool observing;
#if LINK_COUNT == 3
	struct ring_buf pending;
	uint8_t staging[1024];
	bool recording, lost, gap;
	struct boundaries pending_gaps;
#endif
	uint32_t drops;
	struct uart_config line;
	struct counters stats;
};

#define DEV(label) DEVICE_DT_GET(DT_NODELABEL(label))
static struct link links[LINK_COUNT] = {
#ifdef CONFIG_SOC_ESP32S3_PROCPU
	{.uart = DEV(uart1), .hw = UART_LL_GET_HW(1)},
	{.uart = DEV(uart2), .hw = UART_LL_GET_HW(2)},
	{.uart = DEV(uart0), .hw = UART_LL_GET_HW(0)},
#else
	{.cdc = DEV(cdc_acm_uart1), .uart = DEV(uart0), .hw = uart0_hw},
	{.cdc = DEV(cdc_acm_uart2), .uart = DEV(uart1), .hw = uart1_hw},
#endif
};
static enum probe_mode current;
static bool storing, pulsing;

static bool listening(const struct link *link)
{
#if LINK_COUNT == 3
	return link->observing || link->recording;
#else
	return link->observing;
#endif
}

bool bridge_pulse_begin(void)
{
	unsigned int key = irq_lock();
	bool ready = current == LIVE && !storing && !pulsing;
	if (ready) {
		pulsing = true;
	}
	irq_unlock(key);
	return ready;
}

void bridge_pulse_end(void)
{
	unsigned int key = irq_lock();
	pulsing = false;
	irq_unlock(key);
}

/* RP2040 flash operations can stall execution from XIP. Reserve both
 * links for the write, without holding an IRQ lock while NVS runs. */
bool bridge_storage_begin(void)
{
	unsigned int key = irq_lock();
	bool idle = !fixture_busy() && current == LIVE && !storing && !pulsing;
	for (size_t i = 0; i < LINK_COUNT; i++) {
		struct link *link = &links[i];
		idle &= !link->io.dtr && !link->io.remote && !listening(link);
	}
	if (idle) {
		storing = true;
	}
	irq_unlock(key);
	return idle;
}

void bridge_storage_end(void)
{
	unsigned int key = irq_lock();
	storing = false;
	irq_unlock(key);
}

static const struct uart_config diagnostic = {
	.baudrate = 115200,
	.data_bits = UART_CFG_DATA_BITS_8,
	.stop_bits = UART_CFG_STOP_BITS_1,
	.parity = UART_CFG_PARITY_NONE,
	.flow_ctrl = UART_CFG_FLOW_CTRL_NONE,
};

static int write_cdc(void *context, const uint8_t *bytes, int len)
{
	struct link *link = context;
	return uart_fifo_fill(link->cdc, bytes, len);
}

/* Prime the PL011 FIFO directly. Zephyr's TX-enable function synchronously
 * calls the callback until TX is masked, which can stall USB at low rates.
 * A nonempty queue after the kick implies a full FIFO, so the hardware will
 * cross its TX threshold and deliver the next interrupt.
 */
static void kick(struct link *link)
{
	struct transport *io = &link->io;

	/* In internal loopback we control the sender. Reserve room for the
	 * 32-byte RX and TX FIFOs, shift registers and the next FIFO fill.
	 * External peers cannot be throttled without RTS/CTS wiring.
	 */
	if (current == INTERNAL && ring_buf_space_get(&io->to_host) < 4 * UART_BATCH) {
		tx_irq(link->hw, false);
		return;
	}
	for (int n = 0; n < 2; n++) {
		int sent = transfer(&io->to_uart, write_uart, link->hw);
		if (sent <= 0) {
			break;
		}
		link->stats.tx += sent;
	}
	if (ring_buf_is_empty(&io->to_uart)) {
		tx_irq(link->hw, false);
	} else {
		tx_irq(link->hw, true);
	}
	if (link->cdc && !io->remote && transport_resume(io)) {
		uart_irq_rx_enable(link->cdc);
	}
}

static void physical_irq(const struct device *dev, void *context)
{
	struct link *link = context;
	board_uart_t *hw = link->hw;
	ARG_UNUSED(dev);
	if (!link->io.active && !listening(link)) {
		/* A late level IRQ must not retrigger forever after close. */
		uart_irq_rx_disable(dev);
		tx_irq(hw, false);
		flush_rx(hw);
		return;
	}
	uint8_t bytes[UART_BATCH];
#if LINK_COUNT == 3
	uint32_t faults = link->stats.overflow + link->stats.framing + link->stats.errors;
#endif
	size_t n = receive_uart(dev, hw, bytes, sizeof(bytes), &link->stats);
#if LINK_COUNT == 3
	if (link->recording &&
	    faults != link->stats.overflow + link->stats.framing + link->stats.errors) {
		link->lost = true;
	}
#endif
	if (n) {
#if LINK_COUNT == 3
		if (link->recording && !link->lost) {
			link->lost = ring_buf_put(&link->pending, bytes, n) != n;
		}
#endif
		if (link->io.active) {
			link->stats.overflow += n - ring_buf_put(&link->io.to_host, bytes, n);
		}
		if (link->observing) {
			link->drops += n - ring_buf_put(&link->monitor, bytes, n);
		}
		if (link->cdc && link->io.active && !link->io.remote) {
			uart_irq_tx_enable(link->cdc);
		}
	}
	kick(link);
}

static void cdc_irq(const struct device *dev, void *context)
{
	struct link *link = context;
	struct transport *io = &link->io;
	uint8_t bytes[CHUNK];
	unsigned int key = irq_lock();
	bool connected = io->active && !io->remote;
	uart_irq_update(dev);
	if (uart_irq_rx_ready(dev)) {
		int space = connected ? MIN(ring_buf_space_get(&io->to_uart), sizeof(bytes))
				      : sizeof(bytes);
		int got = space ? uart_fifo_read(dev, bytes, space) : 0;
		if (got < 0) {
			link->stats.errors++;
			uart_irq_rx_disable(dev);
		} else if (!connected) {
			io->discarded += got;
		} else {
			ring_buf_put(&io->to_uart, bytes, got);
			kick(link);
			if (!ring_buf_space_get(&io->to_uart)) {
				io->throttled = true;
				uart_irq_rx_disable(dev);
			}
		}
	}
	if (!connected) {
		uart_irq_tx_disable(dev);
	} else if (uart_irq_tx_ready(dev)) {
		int sent = transfer(&io->to_host, write_cdc, link);
		if (sent < 0) {
			link->stats.errors++;
		} else {
			link->stats.rx += sent;
			if (current == INTERNAL && sent > 0) {
				kick(link);
			}
		}
		if (ring_buf_is_empty(&io->to_host) || sent <= 0) {
			uart_irq_tx_disable(dev);
		}
	}
	irq_unlock(key);
}

static void mark_gap(struct link *link)
{
#if LINK_COUNT == 3
	if (link->recording) {
		link->gap = true;
		struct boundaries *g = &link->pending_gaps;
		uint16_t offset = ring_buf_size_get(&link->pending);
		if (g->count && g->at[g->count - 1] == offset) {
			return;
		}
		if (g->count == ARRAY_SIZE(g->at)) {
			link->lost = true;
		} else {
			g->at[g->count++] = offset;
		}
	}
#endif
}

static void stop(struct link *link)
{
	mark_gap(link);
	uart_irq_rx_disable(link->uart);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
	uart_irq_err_disable(link->uart);
#endif
	uart_irq_tx_disable(link->uart);
	if (link->cdc) {
		uart_irq_tx_disable(link->cdc);
	}
	transport_stop(&link->io);
	/* Drain incoming host bytes even when diagnostics own the UART. */
	if (link->cdc) {
		uart_irq_rx_enable(link->cdc);
	}
	flush_rx(link->hw);
}

static void listen_only(struct link *link)
{
	if (listening(link) && !link->io.active) {
		flush_rx(link->hw);
		uart_irq_rx_enable(link->uart);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
		uart_irq_err_enable(link->uart);
#endif
	}
}

#if LINK_COUNT == 3
int bridge_record(unsigned int index, bool enable)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	if (enable && (storing || current == EXTERNAL)) {
		irq_unlock(key);
		return -EBUSY;
	}
	bool was_listening = listening(link);
	link->recording = enable;
	if (enable) {
		ring_buf_init(&link->pending, sizeof(link->staging), link->staging);
		link->lost = link->gap = false;
		link->pending_gaps.count = 0;
		if (!was_listening && !link->io.active) {
			listen_only(link);
			/* RX had no owner. Like the FIFO, discard latched errors
			 * from before arming, with the error source now enabled
			 * and the ISR still locked out. Never drain a live owner. */
			(void)uart_err_check(link->uart);
		}
	} else if (was_listening && !link->observing && !link->io.active) {
		uart_irq_rx_disable(link->uart);
		uart_irq_err_disable(link->uart);
	}
	irq_unlock(key);
	return 0;
}

unsigned int bridge_recording(void)
{
	unsigned int key = irq_lock();
	unsigned int mask = 0;
	for (unsigned int i = 0; i < LINK_COUNT; i++) {
		if (links[i].recording) {
			mask |= BIT(i);
		}
	}
	irq_unlock(key);
	return mask;
}

void bridge_scrub(unsigned int index)
{
	/* Only called after capture is stopped, under the recorder mutex. */
	memset(links[index].staging, 0, sizeof(links[index].staging));
}

size_t bridge_drain(unsigned int index, uint8_t *bytes, size_t size, bool *lost, bool *gap,
		    struct boundaries *out)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	size_t n = ring_buf_get(&link->pending, bytes, size);
	*lost = link->lost;
	*gap = link->gap;
	struct boundaries *g = &link->pending_gaps;
	out->count = 0;
	unsigned int keep = 0;
	for (unsigned int j = 0; j < g->count; j++) {
		if (g->at[j] < n) {
			out->at[out->count++] = g->at[j];
		} else {
			g->at[keep++] = g->at[j] - n;
		}
	}
	g->count = keep;
	irq_unlock(key);
	return n;
}
#endif

static int apply(struct link *link, bool force)
{
	struct uart_config cfg;
	bool live =
		current != EXTERNAL && (link->io.remote || (link->io.dtr && !link->io.usb_denied));
	if (current == EXTERNAL) {
		cfg = diagnostic;
	} else if (!live) {
		stop(link);
		internal_loop(link->hw, false);
		listen_only(link);
		return 0;
	} else if (link->io.remote || !link->cdc) {
		cfg = link->line;
	} else if (uart_config_get(link->cdc, &cfg) || !valid_line(&cfg)) {
		stop(link);
		listen_only(link);
		link->stats.rejected++;
		return -EINVAL;
	}
	if (!force && link->io.active && same_line(&cfg, &link->line)) {
		return 0;
	}
	stop(link);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
	if (current != INTERNAL && !uart_ll_is_tx_idle(link->hw)) {
		listen_only(link);
		return -EBUSY;
	}
#endif
	int err = uart_configure(link->uart, &cfg);
	if (err) {
		listen_only(link);
		link->stats.rejected++;
		return err;
	}
	link->line = cfg;
	if (current == INTERNAL) {
		internal_loop(link->hw, true);
	} else {
		internal_loop(link->hw, false);
	}
	flush_rx(link->hw);
	if (live) {
		link->io.active = true;
		uart_irq_rx_enable(link->uart);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
		uart_irq_err_enable(link->uart);
#endif
	}
	return 0;
}

int bridge_init(void)
{
	for (size_t i = 0; i < LINK_COUNT; i++) {
		struct link *link = &links[i];
		if ((link->cdc && !device_is_ready(link->cdc)) || !device_is_ready(link->uart)) {
			return -ENODEV;
		}
		transport_init(&link->io);
		ring_buf_init(&link->monitor, sizeof(link->copy), link->copy);
		if (uart_config_get(link->uart, &link->line) ||
		    uart_irq_callback_user_data_set(link->uart, physical_irq, link) ||
		    (link->cdc && uart_irq_callback_user_data_set(link->cdc, cdc_irq, link))) {
			return -EIO;
		}
		stop(link);
	}
	return 0;
}

void bridge_line_changed(const struct device *cdc, bool control)
{
#if LINK_COUNT == 3
	if (control && cdc == DEV(cdc_mux)) {
		uint32_t dtr = 0;
		mux_dtr(!uart_line_ctrl_get(cdc, UART_LINE_CTRL_DTR, &dtr) && dtr);
		return;
	}
#endif
	if (control && cdc == DEV(cdc_acm_uart0)) {
		uint32_t dtr = 0;
		if (!uart_line_ctrl_get(cdc, UART_LINE_CTRL_DTR, &dtr) && !dtr) {
			(void)bridge_mode(LIVE);
		}
		return;
	}
	for (size_t i = 0; i < LINK_COUNT; i++) {
		struct link *link = &links[i];
		if (link->cdc != cdc) {
			continue;
		}
		unsigned int key = irq_lock();
		if (control) {
			uint32_t dtr = 0;
			bool open = !uart_line_ctrl_get(cdc, UART_LINE_CTRL_DTR, &dtr) && dtr;
			if (storing && open) {
				link->io.usb_denied = true;
			}
			link->stats.sessions += transport_dtr(&link->io, open);
		}
		if (current != EXTERNAL && !link->io.remote) {
			(void)apply(link, false);
		}
		irq_unlock(key);
	}
}

void bridge_disconnect(void)
{
#if LINK_COUNT == 3
	mux_dtr(false);
#endif
	unsigned int key = irq_lock();
	if (current == EXTERNAL) {
		indicator_enable(false);
	}
	bool testing = current == INTERNAL;
	current = LIVE;
	for (size_t i = 0; i < LINK_COUNT; i++) {
		if (testing) {
			bridge_release(i, false);
			bridge_release(i, true);
		}
		(void)transport_dtr(&links[i].io, false);
		if (!links[i].io.remote) {
			(void)apply(&links[i], true);
		}
	}
	irq_unlock(key);
}

struct snapshot bridge_snapshot(unsigned int index, bool reset)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	struct snapshot state = {
		.stats = link->stats,
		.line = link->line,
		.dtr = link->io.dtr,
		.active = link->io.active,
		.mode = current,
		.remote = link->io.remote,
		.observing = link->observing,
		.observer_drops = link->drops,
	};
	state.stats.discarded = link->io.discarded;
	if (reset) {
		link->io.discarded = 0;
		link->drops = 0;
		link->stats = (struct counters){0};
	}
	irq_unlock(key);
	return state;
}

int bridge_mode(enum probe_mode mode)
{
	unsigned int key = irq_lock();
	int err = 0;
	if (mode != current) {
		if (pulsing || storing || fixture_busy()) {
			irq_unlock(key);
			return -EBUSY;
		}
		for (size_t i = 0; i < LINK_COUNT; i++) {
#if LINK_COUNT == 3
			if (mode == EXTERNAL && links[i].recording) {
				irq_unlock(key);
				return -EBUSY;
			}
#endif
			if ((links[i].io.remote || (!links[i].cdc && links[i].io.dtr)) &&
			    mode != LIVE) {
				irq_unlock(key);
				return -EBUSY;
			}
		}
		for (size_t i = 0; i < LINK_COUNT; i++) {
			/* Never convert a test client into a live transmitter. */
			if (links[i].io.remote) {
				bridge_release(i, false);
			}
			bridge_release(i, true);
		}
#if LINK_COUNT == 3
		mux_disconnect();
#endif
		bool was_external = current == EXTERNAL;
		current = mode;
		for (size_t i = 0; i < LINK_COUNT; i++) {
			int rc = apply(&links[i], true);
			/* Exiting diagnostics succeeds even if a link must stay inactive
			 * due to an invalid host setting. Its rejection remains visible. */
			if (rc && !(mode == LIVE && rc == -EINVAL)) {
				err = rc;
			}
		}
		if (was_external != (mode == EXTERNAL)) {
			indicator_enable(mode == EXTERNAL && !err);
		}
	}
	irq_unlock(key);
	return err;
}

int bridge_exchange(unsigned int index)
{
	static const uint8_t message[] = "UART Debug Probe Loopback\n";
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	if (current != EXTERNAL) {
		irq_unlock(key);
		return -ECANCELED;
	}
	flush_rx(link->hw);
	int sent = write_uart(link->hw, message, sizeof(message) - 1);
	irq_unlock(key);
	if (sent != sizeof(message) - 1) {
		return -EIO;
	}
	int64_t deadline = k_uptime_get() + 200;
	size_t n = 0;
	while (n < sizeof(message) - 1 && k_uptime_get() < deadline) {
		key = irq_lock();
		if (current != EXTERNAL) {
			irq_unlock(key);
			return -ECANCELED;
		}
		uint8_t byte;
		int rc = uart_poll_in(link->uart, &byte);
		irq_unlock(key);
		if (rc) {
			k_sleep(K_MSEC(1));
		} else if (byte != message[n++]) {
			return -EBADMSG;
		}
	}
	return n == sizeof(message) - 1 ? 0 : -ETIMEDOUT;
}

/* A single network worker owns the sockets. The console can revoke a claim
 * under the same lock, but cannot issue a replacement one. */
bool bridge_owned(unsigned int index, bool observer)
{
	unsigned int key = irq_lock();
	bool owned = observer ? links[index].observing : links[index].io.remote;
	irq_unlock(key);
	return owned;
}

int bridge_acquire(unsigned int index, bool observer)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	int rc = -EBUSY;
	if (!storing && current != EXTERNAL) {
		if (observer && !link->observing) {
			bool first = !listening(link);
			ring_buf_reset(&link->monitor);
			link->observing = true;
			if (first) {
				listen_only(link);
			}
			rc = 0;
		} else if (!observer && transport_claim(&link->io)) {
			link->line = diagnostic;
			rc = apply(link, true);
			if (rc) {
				link->io.remote = false;
			} else {
				link->stats.sessions++;
			}
		}
	}
	irq_unlock(key);
	return rc;
}

void bridge_release(unsigned int index, bool observer)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	if (observer) {
		bool prior = link->observing;
		link->observing = false;
		if (prior && !listening(link) && !link->io.active) {
			uart_irq_rx_disable(link->uart);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
			uart_irq_err_disable(link->uart);
#endif
		}
		ring_buf_reset(&link->monitor);
	} else if (link->io.remote) {
		stop(link);
		link->io.remote = false;
		internal_loop(link->hw, false);
		listen_only(link);
	}
	irq_unlock(key);
}

static int write_link(unsigned int index, const uint8_t *bytes, size_t len, bool usb)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	int n = -ECANCELED;
	if (link->io.remote != usb && link->io.active) {
		n = ring_buf_put(&link->io.to_uart, bytes, len);
		kick(link);
	}
	irq_unlock(key);
	return n;
}

static int read_link(unsigned int index, bool observer, uint8_t *bytes, size_t len, bool usb)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	int n = -ECANCELED;
	if (observer && link->observing) {
		n = ring_buf_get(&link->monitor, bytes, len);
	} else if (!observer && link->io.remote != usb && link->io.active) {
		n = ring_buf_get(&link->io.to_host, bytes, len);
		link->stats.rx += n;
		if (current == INTERNAL && n) {
			kick(link);
		}
	}
	irq_unlock(key);
	return n;
}

static uint32_t control_link(unsigned int index, uint8_t command, uint32_t value, bool usb)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	struct uart_config cfg = link->line;
	uint32_t result = 0;
	if (link->io.remote == usb) {
		goto done;
	}
	if (command == PURGE) {
		if (value >= 1 && value <= 3) {
			if (value & 1) {
				link->io.discarded += ring_buf_size_get(&link->io.to_host);
				ring_buf_reset(&link->io.to_host);
				mark_gap(link);
				flush_rx(link->hw);
			}
			if (value & 2) {
				link->io.discarded += ring_buf_size_get(&link->io.to_uart);
				ring_buf_reset(&link->io.to_uart);
			}
			kick(link);
			result = value;
		}
		goto done;
	}
	switch (command) {
	case BAUD:
		result = cfg.baudrate;
		cfg.baudrate = value;
		break;
	case DATA_BITS:
		result = cfg.data_bits + 5;
		cfg.data_bits = value - 5;
		break;
	case PARITY:
		result = cfg.parity + 1;
		cfg.parity = value - 1;
		break;
	case STOP_BITS:
		result = cfg.stop_bits == UART_CFG_STOP_BITS_2 ? 2 : 1;
		cfg.stop_bits = value == 2 ? UART_CFG_STOP_BITS_2 : UART_CFG_STOP_BITS_1;
		if (value > 2) {
			goto done;
		}
		break;
	default:
		goto done;
	}
	if (value && value != result && valid_line(&cfg)) {
		struct uart_config old = link->line;
		link->line = cfg;
		if (apply(link, true) == 0) {
			result = value;
		} else {
			link->line = old;
			if (apply(link, true)) {
				if (usb) {
					transport_dtr(&link->io, false);
				} else {
					bridge_release(index, false);
				}
			}
		}
	}
done:
	irq_unlock(key);
	return result;
}

int bridge_write(unsigned int index, const uint8_t *bytes, size_t len)
{
	return write_link(index, bytes, len, false);
}

int bridge_read(unsigned int index, bool observer, uint8_t *bytes, size_t len)
{
	return read_link(index, observer, bytes, len, false);
}

uint32_t bridge_control(unsigned int index, uint8_t command, uint32_t value)
{
	return control_link(index, command, value, false);
}

#if LINK_COUNT == 3
void mux_disconnect(void)
{
	unsigned key = irq_lock();
	for (unsigned i = 0; i < LINK_COUNT; i++) {
		struct link *link = &links[i];
		if (link->io.dtr) {
			transport_dtr(&link->io, false);
			(void)apply(link, true);
		}
	}
	irq_unlock(key);
}

int mux_exchange(unsigned channel, uint8_t op, uint32_t *value, const uint8_t *input, size_t count,
		 uint8_t *output, size_t *size)
{
	if (channel >= LINK_COUNT || count > MUX_BYTES || *size > MUX_BYTES) {
		return -EINVAL;
	}
	unsigned key = irq_lock();
	struct link *link = &links[channel];
	int rc = -EINVAL;
	size_t capacity = *size;
	*size = 0;
	if (op == MUX_OPEN) {
		rc = -EBUSY;
		if (!storing && current != EXTERNAL && !link->io.remote && !link->io.dtr) {
			link->line = diagnostic;
			transport_dtr(&link->io, true);
			rc = apply(link, true);
			if (rc) {
				transport_dtr(&link->io, false);
			} else {
				link->stats.sessions++;
			}
		}
	} else if (!link->io.dtr || link->io.remote) {
		rc = -ENOTCONN;
	} else if (op == MUX_CLOSE) {
		transport_dtr(&link->io, false);
		rc = apply(link, true);
	} else if (op == MUX_IO) {
		int sent = write_link(channel, input, count, true);
		int got = read_link(channel, false, output, capacity, true);
		if (sent >= 0 && got >= 0) {
			*value = sent;
			*size = got;
			rc = 0;
		} else {
			rc = -EIO;
		}
	} else if (op == MUX_LINE && count == 1) {
		*value = control_link(channel, input[0], *value, true);
		rc = 0;
	}
	irq_unlock(key);
	return rc;
}
#endif
