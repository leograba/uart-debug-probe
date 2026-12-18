#include <zephyr/kernel.h>
#include <hardware/structs/uart.h>
#include "indicator.h"
#include "probe.h"
#include "transport.h"

/* One core. State changes, queue operations and FIFO kicks share the IRQ lock.
 * No sleeps, shell output or unbounded waits inside these critical sections.
 */
BUILD_ASSERT(!IS_ENABLED(CONFIG_SMP));

struct link {
	const struct device *cdc;
	const struct device *uart;
	uart_hw_t *hw;
	struct transport io;
	struct uart_config line;
	struct counters stats;
};

#define DEV(label) DEVICE_DT_GET(DT_NODELABEL(label))
static struct link links[LINK_COUNT] = {
	{.cdc = DEV(cdc_acm_uart1), .uart = DEV(uart0), .hw = uart0_hw},
	{.cdc = DEV(cdc_acm_uart2), .uart = DEV(uart1), .hw = uart1_hw},
};
static enum probe_mode current;
static const struct uart_config diagnostic = {
	.baudrate = 115200,
	.data_bits = UART_CFG_DATA_BITS_8,
	.stop_bits = UART_CFG_STOP_BITS_1,
	.parity = UART_CFG_PARITY_NONE,
	.flow_ctrl = UART_CFG_FLOW_CTRL_NONE,
};

static int write_uart(void *context, const uint8_t *bytes, int len)
{
	uart_hw_t *hw = context;
	int n = 0;
	while (n < len && !(hw->fr & UART_UARTFR_TXFF_BITS)) {
		hw->dr = bytes[n++];
	}
	return n;
}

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
	if (current == INTERNAL && ring_buf_space_get(&io->to_host) < 2 * CHUNK) {
		link->hw->imsc &= ~UART_UARTIMSC_TXIM_BITS;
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
		link->hw->imsc &= ~UART_UARTIMSC_TXIM_BITS;
	} else {
		link->hw->imsc |= UART_UARTIMSC_TXIM_BITS;
	}
	if (transport_resume(io)) {
		uart_irq_rx_enable(link->cdc);
	}
}

static void physical_irq(const struct device *dev, void *context)
{
	struct link *link = context;
	uart_hw_t *hw = link->hw;
	ARG_UNUSED(dev);
	if (!link->io.active) {
		return;
	}
	uint8_t bytes[32];
	size_t n = 0;
	while (n < sizeof(bytes) && !(hw->fr & UART_UARTFR_RXFE_BITS)) {
		uint32_t word = hw->dr;
		link->stats.overflow += !!(word & UART_UARTDR_OE_BITS);
		link->stats.framing += !!(word & UART_UARTDR_FE_BITS);
		link->stats.errors += !!(word & (UART_UARTDR_PE_BITS | UART_UARTDR_BE_BITS));
		bytes[n++] = (uint8_t)word;
	}
	if (n) {
		link->stats.overflow += n - ring_buf_put(&link->io.to_host, bytes, n);
		uart_irq_tx_enable(link->cdc);
	}
	kick(link);
}

static void cdc_irq(const struct device *dev, void *context)
{
	struct link *link = context;
	struct transport *io = &link->io;
	uint8_t bytes[CHUNK];
	unsigned int key = irq_lock();
	uart_irq_update(dev);
	if (uart_irq_rx_ready(dev)) {
		int space = io->active ? MIN(ring_buf_space_get(&io->to_uart), sizeof(bytes))
				       : sizeof(bytes);
		int got = space ? uart_fifo_read(dev, bytes, space) : 0;
		if (got < 0) {
			link->stats.errors++;
		} else if (!io->active) {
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
	if (uart_irq_tx_ready(dev)) {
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

static void flush_rx(uart_hw_t *hw)
{
	for (int i = 0; i < 32 && !(hw->fr & UART_UARTFR_RXFE_BITS); i++) {
		(void)hw->dr;
	}
	hw->rsr = 0;
}

static void stop(struct link *link)
{
	uart_irq_rx_disable(link->uart);
	uart_irq_tx_disable(link->uart);
	uart_irq_tx_disable(link->cdc);
	transport_stop(&link->io);
	/* Drain incoming host bytes even when diagnostics own the UART. */
	uart_irq_rx_enable(link->cdc);
	flush_rx(link->hw);
}

static int apply(struct link *link, bool force)
{
	struct uart_config cfg;
	bool live = current != EXTERNAL && link->io.dtr;
	if (current == EXTERNAL) {
		cfg = diagnostic;
	} else if (!live) {
		stop(link);
		link->hw->cr &= ~UART_UARTCR_LBE_BITS;
		return 0;
	} else if (uart_config_get(link->cdc, &cfg) || !valid_line(&cfg)) {
		stop(link);
		link->stats.rejected++;
		return -EINVAL;
	}
	if (!force && link->io.active && same_line(&cfg, &link->line)) {
		return 0;
	}
	stop(link);
	int err = uart_configure(link->uart, &cfg);
	if (err) {
		link->stats.rejected++;
		return err;
	}
	link->line = cfg;
	if (current == INTERNAL) {
		link->hw->cr |= UART_UARTCR_LBE_BITS;
	} else {
		link->hw->cr &= ~UART_UARTCR_LBE_BITS;
	}
	flush_rx(link->hw);
	if (live) {
		link->io.active = true;
		uart_irq_rx_enable(link->uart);
	}
	return 0;
}

int bridge_init(void)
{
	for (size_t i = 0; i < LINK_COUNT; i++) {
		struct link *link = &links[i];
		if (!device_is_ready(link->cdc) || !device_is_ready(link->uart)) {
			return -ENODEV;
		}
		transport_init(&link->io);
		if (uart_config_get(link->uart, &link->line) ||
		    uart_irq_callback_user_data_set(link->uart, physical_irq, link) ||
		    uart_irq_callback_user_data_set(link->cdc, cdc_irq, link)) {
			return -EIO;
		}
		stop(link);
	}
	return 0;
}

void bridge_line_changed(const struct device *cdc, bool control)
{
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
			link->stats.sessions += transport_dtr(&link->io, open);
		}
		if (current != EXTERNAL) {
			(void)apply(link, false);
		}
		irq_unlock(key);
	}
}

void bridge_disconnect(void)
{
	unsigned int key = irq_lock();
	if (current == EXTERNAL) {
		indicator_enable(false);
	}
	current = LIVE;
	for (size_t i = 0; i < LINK_COUNT; i++) {
		(void)transport_dtr(&links[i].io, false);
		(void)apply(&links[i], true);
	}
	irq_unlock(key);
}

struct snapshot bridge_snapshot(unsigned int index, bool reset)
{
	struct link *link = &links[index];
	unsigned int key = irq_lock();
	struct snapshot state = {link->stats, link->line, link->io.dtr, link->io.active, current};
	state.stats.discarded = link->io.discarded;
	if (reset) {
		link->io.discarded = 0;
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
