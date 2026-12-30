#include <zephyr/ztest.h>
#include "transport.h"
#include "radio_health.h"

static struct transport a, b;
static uint8_t payload[QUEUE_BYTES];
static const struct uart_config standard = {
	.baudrate = 115200,
	.data_bits = UART_CFG_DATA_BITS_8,
	.stop_bits = UART_CFG_STOP_BITS_1,
};

static void reset(void *fixture)
{
	ARG_UNUSED(fixture);
	transport_init(&a);
	transport_init(&b);
	for (size_t i = 0; i < sizeof(payload); i++) {
		payload[i] = (uint8_t)i;
	}
}

ZTEST(transport, test_independent_sessions)
{
	zassert_true(transport_dtr(&a, true));
	zassert_false(transport_dtr(&a, true));
	zassert_false(b.dtr);
	zassert_true(transport_dtr(&b, true));
	ring_buf_put(&b.to_host, payload, 23);
	transport_dtr(&a, false);
	zassert_true(b.dtr);
	zassert_equal(ring_buf_size_get(&b.to_host), 23);
}

ZTEST(transport, test_diagnostic_pause_and_disconnect)
{
	transport_dtr(&a, true);
	a.active = true;
	a.throttled = true;
	ring_buf_put(&a.to_host, payload, CHUNK);
	ring_buf_put(&a.to_uart, payload, CHUNK);
	transport_stop(&a);
	zassert_true(a.dtr);
	zassert_false(a.active || a.throttled);
	zassert_true(ring_buf_is_empty(&a.to_uart));
	zassert_true(ring_buf_is_empty(&a.to_host));
	transport_dtr(&a, false);
	zassert_false(a.dtr);
	zassert_true(transport_dtr(&a, true));
}

ZTEST(transport, test_close_accounts_for_pending_bytes_once)
{
	transport_dtr(&a, true);
	ring_buf_put(&a.to_uart, payload, 91);
	ring_buf_put(&a.to_host, payload, 32);
	transport_dtr(&a, false);
	transport_stop(&a);
	zassert_equal(a.discarded, 123);
	zassert_true(transport_dtr(&a, true));
	zassert_true(ring_buf_is_empty(&a.to_uart));
	zassert_true(ring_buf_is_empty(&a.to_host));
}

ZTEST(transport, test_capacity_and_backpressure)
{
	zassert_equal(ring_buf_put(&a.to_uart, payload, QUEUE_BYTES), QUEUE_BYTES);
	zassert_equal(ring_buf_put(&a.to_uart, payload, 1), 0);
	a.throttled = true;
	ring_buf_consume(&a.to_uart, CHUNK - 1);
	zassert_false(transport_resume(&a));
	ring_buf_consume(&a.to_uart, 1);
	zassert_true(transport_resume(&a));
	zassert_false(transport_resume(&a));
}

static int answer(void *ctx, const uint8_t *bytes, int count)
{
	ARG_UNUSED(bytes);
	ARG_UNUSED(count);
	return *(int *)ctx;
}

ZTEST(transport, test_failed_writes_preserve_data)
{
	ring_buf_put(&a.to_uart, payload, CHUNK);
	int responses[] = {0, -EIO, CHUNK + 1};
	for (size_t i = 0; i < ARRAY_SIZE(responses); i++) {
		zassert_true(transfer(&a.to_uart, answer, &responses[i]) <= 0);
		zassert_equal(ring_buf_size_get(&a.to_uart), CHUNK);
	}
	uint8_t got[CHUNK];
	ring_buf_get(&a.to_uart, got, CHUNK);
	zassert_mem_equal(got, payload, CHUNK);
}

static int sink(void *ctx, const uint8_t *bytes, int count)
{
	int *offset = ctx;
	int n = MIN(count, 7);
	zassert_mem_equal(bytes, &payload[*offset], n);
	*offset += n;
	return n;
}

ZTEST(transport, test_short_writes_wrap_and_refill)
{
	ring_buf_put(&a.to_uart, payload, QUEUE_BYTES - 17);
	ring_buf_consume(&a.to_uart, QUEUE_BYTES - 17);
	int offset = 0;
	ring_buf_put(&a.to_uart, payload, CHUNK);
	zassert_equal(transfer(&a.to_uart, sink, &offset), 7);
	ring_buf_put(&a.to_uart, payload + CHUNK, QUEUE_BYTES - CHUNK);
	while (offset < QUEUE_BYTES) {
		zassert_true(transfer(&a.to_uart, sink, &offset) > 0);
	}
	zassert_equal(transfer(&a.to_uart, sink, &offset), 0);
}

ZTEST(transport, test_baud_limits)
{
	struct uart_config cfg = standard;
	uint32_t rates[] = {0, 299, 300, 9600, 115200, 3000000, 3000001, UINT32_MAX};
	for (size_t i = 0; i < ARRAY_SIZE(rates); i++) {
		cfg.baudrate = rates[i];
		zassert_equal(valid_line(&cfg), i >= 2 && i <= 5);
		zassert_equal(same_line(&cfg, &standard), rates[i] == 115200);
	}
}

ZTEST(transport, test_framing)
{
	struct uart_config cfg = standard;
	cfg.parity = UART_CFG_PARITY_EVEN;
	cfg.stop_bits = UART_CFG_STOP_BITS_2;
	cfg.data_bits = UART_CFG_DATA_BITS_7;
	zassert_true(valid_line(&cfg));
	zassert_false(same_line(&cfg, &standard));
	cfg.parity = UART_CFG_PARITY_MARK;
	zassert_false(valid_line(&cfg));
	cfg = standard;
	cfg.stop_bits = UART_CFG_STOP_BITS_1_5;
	zassert_false(valid_line(&cfg));
	cfg = standard;
	cfg.data_bits = UART_CFG_DATA_BITS_9;
	zassert_false(valid_line(&cfg));
	cfg = standard;
	cfg.flow_ctrl = UART_CFG_FLOW_CTRL_RTS_CTS;
	zassert_false(valid_line(&cfg));
}
ZTEST_SUITE(transport, NULL, NULL, reset, NULL, NULL);

ZTEST(transport, test_wireless_claim_survives_usb_dtr_changes)
{
	zassert_true(transport_claim(&a));
	zassert_false(transport_claim(&a));
	a.active = true;
	ring_buf_put(&a.to_host, payload, 23);
	zassert_false(transport_dtr(&a, true));
	transport_dtr(&a, false);
	zassert_true(a.active && a.remote);
	zassert_equal(ring_buf_size_get(&a.to_host), 23);
	zassert_true(transport_dtr(&b, true));
	zassert_false(transport_claim(&b));
	transport_dtr(&b, false);
	zassert_true(transport_claim(&b));
}

ZTEST(transport, test_denied_usb_open_cannot_lock_out_next_writer)
{
	zassert_true(transport_claim(&a));
	zassert_false(transport_dtr(&a, true));
	zassert_true(a.usb_denied);
	transport_stop(&a);
	a.remote = false;
	zassert_true(transport_claim(&a));
	a.remote = false;
	zassert_false(transport_dtr(&a, true));
	zassert_true(a.usb_denied);
	transport_dtr(&a, false);
	zassert_true(transport_dtr(&a, true));
	zassert_false(a.usb_denied);
	zassert_false(transport_claim(&a));
}

ZTEST(transport, test_controller_recovery_excludes_usb_and_requires_consecutive_failures)
{
	struct radio_health h = {0};

	for (int i = 0; i < 10; i++) {
		zassert_false(radio_sample(&h, false, false));
	}
	zassert_equal(h.failures, FAILED_CHECKS);
	zassert_false(radio_sample(&h, true, true));
	zassert_false(radio_sample(&h, false, true));
	zassert_false(radio_sample(&h, false, true));
	zassert_false(radio_sample(&h, true, true));
	zassert_equal(h.failures, 0);
	zassert_false(radio_sample(&h, false, true));
	zassert_false(radio_sample(&h, false, true));
	zassert_true(radio_sample(&h, false, true));
	zassert_true(h.recovery_used);
}

ZTEST(transport, test_controller_restart_budget_survives_reset_and_rearms_after_health)
{
	struct radio_health h = {.recovery_used = true};

	for (int i = 0; i < 300; i++) {
		zassert_false(radio_sample(&h, false, true));
	}
	for (int i = 0; i < HEALTHY_CHECKS - 1; i++) {
		zassert_false(radio_sample(&h, true, true));
	}
	zassert_true(h.recovery_used);
	zassert_false(radio_sample(&h, true, true));
	zassert_false(h.recovery_used);
}

#include "recovery.h"

ZTEST(transport, test_boot_watchdog_and_stall_budget)
{
	zassert_equal(recovery_marker(0, true, false), NORMAL_ARMED);
	zassert_equal(recovery_marker(NORMAL_ARMED, false, false), NORMAL_ARMED);
	zassert_equal(recovery_marker(NORMAL_ARMED, true, false), RETRY_ARMED);
	zassert_equal(recovery_marker(RETRY_ARMED, true, false), ENTER_ROM);
	zassert_equal(recovery_marker(GUARD_ARMED, true, true), ENTER_ROM);
	zassert_equal(recovery_marker(0, true, true), GUARD_ARMED);
	zassert_equal(recovery_marker(RETRY_ARMED, false, true), GUARD_ARMED);
}

ZTEST(transport, test_workqueue_progress_and_starvation)
{
	struct progress_budget p = {0};
	for (int i = 0; i < 299; i++) {
		zassert_true(recovery_feed(&p, true));
	}
	zassert_equal(p.good, 299);
	for (int i = 0; i < 19; i++) {
		zassert_true(recovery_feed(&p, false));
	}
	zassert_equal(p.good, 0);
	for (int i = 0; i < 305; i++) {
		zassert_true(recovery_feed(&p, true));
	}
	zassert_equal(p.good, 300);
	for (int i = 0; i < 19; i++) {
		zassert_true(recovery_feed(&p, false));
	}
	zassert_false(recovery_feed(&p, false));
	zassert_false(recovery_feed(&p, true));
}

#include "capture.h"
ZTEST(capture, test_overlap_wrap_freeze)
{
	uint8_t buf[5];
	struct capture c = {.data = buf, .capacity = 5, .length = 3, .pattern = {'a', 'a', 'b'}};
	const char *input = "xxxaaab!";
	for (; *input; input++) {
		capture_push(&c, *input);
	}
	zassert_true(c.matched && c.wrapped);
	zassert_equal(c.used, 5);
	for (int i = 0; i < 5; i++) {
		zassert_equal(buf[capture_index(&c, i)], "xaaab"[i]);
	}
}
ZTEST(capture, test_binary_and_no_trigger)
{
	uint8_t buf[4];
	struct capture c = {.data = buf, .capacity = 4};
	capture_push(&c, 0xff);
	capture_push(&c, 0);
	zassert_false(c.matched || c.wrapped);
	c.length = 2;
	c.pattern[0] = 0xff;
	capture_push(&c, 0xff);
	capture_push(&c, 0);
	zassert_true(c.matched && !c.wrapped);
}
ZTEST_SUITE(capture, NULL, NULL, NULL, NULL, NULL);

ZTEST(capture, test_discontinuous_suffix)
{
	uint8_t buf[64];
	struct capture c = {.data = buf, .capacity = 64, .length = 2, .pattern = {'x', 'y'}};
	capture_push(&c, 'x');
	c.contiguous = 0;
	capture_push(&c, 'y');
	zassert_false(c.matched);
	capture_push(&c, 'x');
	capture_push(&c, 'y');
	zassert_true(c.matched);
}
