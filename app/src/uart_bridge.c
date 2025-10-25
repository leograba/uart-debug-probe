#include <zephyr/kernel.h>
#include <zephyr/device.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/atomic.h>
#include <zephyr/sys/ring_buffer.h>
#include <zephyr/spinlock.h>
#include <zephyr/sys/util.h>
#include <zephyr/sys/__assert.h>

#include <inttypes.h>
#include <string.h>

#include <uart_debug_probe/bridge_state.h>
#include <uart_debug_probe/uart_bridge.h>

LOG_MODULE_REGISTER(uart_bridge, LOG_LEVEL_INF);

#define BRIDGE_RING_BUFFER_SIZE 512U
#define BRIDGE_RX_RESUME_THRESHOLD (BRIDGE_RING_BUFFER_SIZE / 4U)
#define BRIDGE_DTR_POLL_INTERVAL K_MSEC(100)

BUILD_ASSERT(DT_NODE_EXISTS(DT_NODELABEL(cdc_acm_uart1)),
	     "cdc_acm_uart1 node not found; check board overlay.");
BUILD_ASSERT(DT_NODE_EXISTS(DT_NODELABEL(cdc_acm_uart2)),
	     "cdc_acm_uart2 node not found; check board overlay.");

struct uart_bridge_link {
	const struct device *cdc;
	const struct device *uart;

	struct uart_config cached_config;
	bool config_valid;

	struct bridge_state state;
	struct k_work_delayable dtr_work;

	struct ring_buf cdc_to_uart;
	uint8_t cdc_to_uart_buf[BRIDGE_RING_BUFFER_SIZE];

	struct ring_buf uart_to_cdc;
	uint8_t uart_to_cdc_buf[BRIDGE_RING_BUFFER_SIZE];

	bool cdc_rx_throttled;
	bool uart_rx_throttled;
	bool active_cached;

	struct k_spinlock lock;
};

static struct uart_bridge_link links[] = {
	{
		.cdc = DEVICE_DT_GET(DT_NODELABEL(cdc_acm_uart1)),
		.uart = DEVICE_DT_GET(DT_NODELABEL(uart0)),
	},
	{
		.cdc = DEVICE_DT_GET(DT_NODELABEL(cdc_acm_uart2)),
		.uart = DEVICE_DT_GET(DT_NODELABEL(uart1)),
	},
};

#define UART_BRIDGE_LINK_COUNT ARRAY_SIZE(links)

static atomic_t bridges_paused = ATOMIC_INIT(0);
static bool bridge_initialized;

static void bridge_apply_state(struct uart_bridge_link *link);

static void bridge_sync_line_settings(struct uart_bridge_link *link)
{
	struct uart_config cfg;
	int err = uart_config_get(link->cdc, &cfg);

	if (err != 0) {
		LOG_DBG("bridge %p: uart_config_get failed (%d)", link, err);
		return;
	}

	if (link->config_valid &&
	    memcmp(&cfg, &link->cached_config, sizeof(cfg)) == 0) {
		return;
	}

	err = uart_configure(link->uart, &cfg);
	if (err != 0) {
		LOG_WRN("bridge %p: uart_configure failed (%d)", link, err);
		return;
	}

	link->cached_config = cfg;
	link->config_valid = true;

	LOG_DBG("bridge %p: applied baud=%" PRIu32 " parity=%u stop_bits=%u data_bits=%u",
		link, cfg.baudrate, cfg.parity, cfg.stop_bits, cfg.data_bits);
}

static void bridge_handle_rx(struct uart_bridge_link *link,
			     const struct device *src,
			     const struct device *dst,
			     struct ring_buf *rb,
			     bool *rx_throttled)
{
	uint8_t buffer[64];

	while (true) {
		k_spinlock_key_t key = k_spin_lock(&link->lock);
		size_t space = ring_buf_space_get(rb);
		k_spin_unlock(&link->lock, key);

		if (space == 0U) {
			if (!*rx_throttled) {
				uart_irq_rx_disable(src);
				*rx_throttled = true;
			}
			break;
		}

		size_t to_read = MIN(space, sizeof(buffer));
		int recv_len = uart_fifo_read(src, buffer, to_read);

		if (recv_len <= 0) {
			break;
		}

		key = k_spin_lock(&link->lock);
		(void)ring_buf_put(rb, buffer, recv_len);
		size_t remaining = ring_buf_space_get(rb);
		k_spin_unlock(&link->lock, key);

		uart_irq_tx_enable(dst);

		if (remaining == 0U) {
			uart_irq_rx_disable(src);
			*rx_throttled = true;
			break;
		}
	}
}

static void bridge_handle_tx(struct uart_bridge_link *link,
			     const struct device *dst,
			     const struct device *other_dev,
			     struct ring_buf *rb,
			     bool *other_rx_throttled)
{
	uint8_t buffer[64];

	while (true) {
		k_spinlock_key_t key = k_spin_lock(&link->lock);
		uint32_t available = ring_buf_size_get(rb);

		if (available == 0U) {
			k_spin_unlock(&link->lock, key);
			uart_irq_tx_disable(dst);
			break;
		}

		uint32_t got = ring_buf_get(rb, buffer,
					    MIN(available, (uint32_t)sizeof(buffer)));
		uint32_t space_after = ring_buf_space_get(rb);
		k_spin_unlock(&link->lock, key);

		if (got == 0U) {
			uart_irq_tx_disable(dst);
			break;
		}

		int sent = uart_fifo_fill(dst, buffer, got);

		if (sent < got) {
			key = k_spin_lock(&link->lock);
			(void)ring_buf_put(rb, buffer + sent, got - sent);
			k_spin_unlock(&link->lock, key);
			uart_irq_tx_disable(dst);
			break;
		}

		if (*other_rx_throttled && space_after >= BRIDGE_RX_RESUME_THRESHOLD) {
			uart_irq_rx_enable(other_dev);
			*other_rx_throttled = false;
		}
	}
}

static void bridge_irq_handler(const struct device *dev, void *user_data)
{
	struct uart_bridge_link *link = user_data;

	if (!link->active_cached) {
		/* Drain any pending characters to avoid stale data. */
		while (uart_irq_update(dev) && uart_irq_is_pending(dev)) {
			if (uart_irq_rx_ready(dev)) {
				uint8_t tmp[32];

				(void)uart_fifo_read(dev, tmp, sizeof(tmp));
			} else if (uart_irq_tx_ready(dev)) {
				uart_irq_tx_disable(dev);
			}
		}
		return;
	}

	while (uart_irq_update(dev) && uart_irq_is_pending(dev)) {
		if (uart_irq_rx_ready(dev)) {
			if (dev == link->cdc) {
				bridge_handle_rx(link, link->cdc, link->uart,
						 &link->cdc_to_uart,
						 &link->cdc_rx_throttled);
			} else {
				bridge_handle_rx(link, link->uart, link->cdc,
						 &link->uart_to_cdc,
						 &link->uart_rx_throttled);
			}
		}

		if (uart_irq_tx_ready(dev)) {
			if (dev == link->cdc) {
				bridge_handle_tx(link, link->cdc, link->uart,
						 &link->uart_to_cdc,
						 &link->uart_rx_throttled);
			} else {
				bridge_handle_tx(link, link->uart, link->cdc,
						 &link->cdc_to_uart,
						 &link->cdc_rx_throttled);
			}
		}
	}
}

static void bridge_apply_state(struct uart_bridge_link *link)
{
	bool active = bridge_state_is_active(&link->state);

	if (active == link->active_cached) {
		return;
	}

	if (active) {
		k_spinlock_key_t key = k_spin_lock(&link->lock);
		ring_buf_reset(&link->cdc_to_uart);
		ring_buf_reset(&link->uart_to_cdc);
		k_spin_unlock(&link->lock, key);

		link->cdc_rx_throttled = false;
		link->uart_rx_throttled = false;

		bridge_sync_line_settings(link);

		uart_irq_rx_enable(link->cdc);
		uart_irq_rx_enable(link->uart);
	} else {
		uart_irq_rx_disable(link->cdc);
		uart_irq_tx_disable(link->cdc);
		uart_irq_rx_disable(link->uart);
		uart_irq_tx_disable(link->uart);
	}

	link->active_cached = active;
	LOG_DBG("CDC bridge %p active=%d", link, active);
}

static void bridge_poll_dtr(struct k_work *work)
{
	struct uart_bridge_link *link =
		CONTAINER_OF(work, struct uart_bridge_link, dtr_work.work);
	uint32_t dtr = 0U;
	bool asserted = false;
	int err = uart_line_ctrl_get(link->cdc, UART_LINE_CTRL_DTR, &dtr);

	if (err == 0) {
		asserted = (dtr != 0U);
	}

	if (bridge_state_set_dtr(&link->state, asserted)) {
		bridge_apply_state(link);
	} else if (asserted && bridge_state_is_active(&link->state)) {
		/* State unchanged but host may have tweaked line settings. */
		bridge_sync_line_settings(link);
	}

	k_work_schedule(&link->dtr_work, BRIDGE_DTR_POLL_INTERVAL);
}

int uart_bridge_init(void)
{
	if (bridge_initialized) {
		return 0;
	}

	for (size_t i = 0; i < UART_BRIDGE_LINK_COUNT; ++i) {
		struct uart_bridge_link *link = &links[i];

		if (!device_is_ready(link->cdc) || !device_is_ready(link->uart)) {
			LOG_ERR("Bridge devices not ready (cdc:%p uart:%p)", link->cdc, link->uart);
			return -ENODEV;
		}

		link->config_valid = false;
		bridge_state_init(&link->state);

		ring_buf_init(&link->cdc_to_uart, sizeof(link->cdc_to_uart_buf),
			      link->cdc_to_uart_buf);
		ring_buf_init(&link->uart_to_cdc, sizeof(link->uart_to_cdc_buf),
			      link->uart_to_cdc_buf);

		link->cdc_rx_throttled = false;
		link->uart_rx_throttled = false;
		link->active_cached = false;

		/* Seed the UART with whatever configuration the host currently expects. */
		bridge_sync_line_settings(link);

		int err = uart_irq_callback_user_data_set(link->cdc, bridge_irq_handler, link);

		if (err != 0) {
			LOG_ERR("Failed to set CDC IRQ callback (err=%d)", err);
			return err;
		}

		err = uart_irq_callback_user_data_set(link->uart, bridge_irq_handler, link);
		if (err != 0) {
			LOG_ERR("Failed to set UART IRQ callback (err=%d)", err);
			return err;
		}

		uart_irq_rx_disable(link->cdc);
		uart_irq_tx_disable(link->cdc);
		uart_irq_rx_disable(link->uart);
		uart_irq_tx_disable(link->uart);

		k_work_init_delayable(&link->dtr_work, bridge_poll_dtr);
		k_work_schedule(&link->dtr_work, BRIDGE_DTR_POLL_INTERVAL);
	}

	atomic_clear(&bridges_paused);
	bridge_initialized = true;
	LOG_INF("UART bridge initialized");
	return 0;
}

void uart_bridge_set_paused(bool paused)
{
	bool prev = atomic_set(&bridges_paused, paused ? 1 : 0);

	if ((paused ? 1 : 0) == prev) {
		/* Still propagate to ensure state stays in sync. */
	}

	for (size_t i = 0; i < UART_BRIDGE_LINK_COUNT; ++i) {
		if (bridge_state_set_paused(&links[i].state, paused)) {
			bridge_apply_state(&links[i]);
		} else {
			/* Even if state did not formally change, re-apply to
			 * ensure interrupts are correctly configured.
			 */
			bridge_apply_state(&links[i]);
		}
	}
}

bool uart_bridge_is_paused(void)
{
	return atomic_get(&bridges_paused) != 0;
}
