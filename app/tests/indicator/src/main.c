#include <zephyr/ztest.h>
#include "indicator.h"

static atomic_t fail_next;
static atomic_t fail_init;
static atomic_t off_writes;
static struct {
	bool on;
	int64_t time;
} edges[13];
static size_t count;

int indicator_init_off(void)
{
	if (atomic_clear(&fail_init)) {
		return -ENODEV;
	}
	atomic_inc(&off_writes);
	return 0;
}

int indicator_write(bool on, enum radio_light light)
{
	if (count < ARRAY_SIZE(edges)) {
		edges[count].on = on;
		edges[count++].time = k_uptime_get();
	}
	return atomic_clear(&fail_next) ? -EIO : 0;
}

static void expect(bool on, uint32_t pulses)
{
	struct indicator_status led = indicator_snapshot();
	zassert_ok(led.result);
	zassert_equal(led.on, on);
	zassert_equal(led.pulses, pulses);
}

static void stop(void *fixture)
{
	ARG_UNUSED(fixture);
	indicator_network(RADIO_DARK);
	indicator_enable(false);
	k_sleep(K_MSEC(10));
	zassert_false(indicator_snapshot().on);
}

ZTEST(indicator, test_full_pattern_and_repeat)
{
	uint32_t pulses = indicator_snapshot().pulses;
	k_sleep(K_SECONDS(4));
	expect(false, pulses);
	count = 0;
	indicator_enable(true);
	k_sleep(K_MSEC(3300));
	expect(true, pulses + 7);
	zassert_equal(count, ARRAY_SIZE(edges));
	for (size_t i = 0; i < count; i++) {
		zassert_equal(edges[i].on, i % 2 == 0);
		if (i == 0) {
			continue;
		}
		int64_t elapsed = edges[i].time - edges[i - 1].time;
		int expected = i <= 6 ? 120 : (i % 2 ? 350 : 300);
		if (i == 12) {
			expected += 600;
		}
		/* Relative kernel timeouts round up to a tick. */
		zassert_between_inclusive(elapsed, expected, expected + 2);
	}
}

ZTEST(indicator, test_cancel_and_restart_during_long_pulse)
{
	uint32_t pulses = indicator_snapshot().pulses;
	indicator_enable(true);
	k_sleep(K_MSEC(800));
	expect(true, pulses + 4);
	atomic_val_t before = atomic_get(&off_writes);
	indicator_enable(false);
	k_sleep(K_MSEC(10));
	zassert_equal(atomic_get(&off_writes), before + 1);
	expect(false, pulses + 4);
	k_sleep(K_SECONDS(4));
	expect(false, pulses + 4);
	indicator_enable(true);
	k_sleep(K_MSEC(140));
	expect(false, pulses + 5);
}

ZTEST(indicator, test_coalesced_restart_during_pause)
{
	uint32_t pulses = indicator_snapshot().pulses;
	indicator_enable(true);
	k_sleep(K_MSEC(2700));
	expect(false, pulses + 6);
	indicator_enable(false);
	indicator_enable(true);
	k_sleep(K_MSEC(10));
	expect(true, pulses + 7);
}

ZTEST(indicator, test_retry_after_init_failure)
{
	struct indicator_status before = indicator_snapshot();
	indicator_enable(true);
	k_sleep(K_MSEC(10));
	expect(true, before.pulses + 1);
	atomic_set(&fail_init, 1);
	indicator_enable(false);
	k_sleep(K_MSEC(10));
	struct indicator_status failed = indicator_snapshot();
	zassert_equal(failed.result, -ENODEV);
	zassert_equal(failed.errors, before.errors + 1);
	k_sleep(K_MSEC(1010));
	expect(false, before.pulses + 1);
}

ZTEST(indicator, test_write_error_recovers_off)
{
	struct indicator_status before = indicator_snapshot();
	indicator_enable(true);
	k_sleep(K_MSEC(10));
	expect(true, before.pulses + 1);
	atomic_set(&fail_next, 1);
	k_sleep(K_MSEC(150));
	expect(false, before.pulses + 1);
	zassert_equal(indicator_snapshot().errors, before.errors + 1);
	k_sleep(K_MSEC(1000));
	expect(true, before.pulses + 2);
}

ZTEST_SUITE(indicator, NULL, NULL, stop, stop, NULL);

ZTEST(indicator, test_diagnostic_takes_priority_over_network)
{
	uint32_t pulses = indicator_snapshot().pulses;
	indicator_network(RADIO_IDLE);
	k_sleep(K_MSEC(100));
	expect(false, pulses + 1);
	indicator_enable(true);
	k_sleep(K_MSEC(100));
	expect(true, pulses + 2);
	indicator_network(RADIO_RETRY);
	k_sleep(K_MSEC(50));
	expect(false, pulses + 2);
	indicator_enable(false);
	k_sleep(K_MSEC(270));
	expect(true, pulses + 4);
	indicator_network(RADIO_DARK);
	k_sleep(K_MSEC(10));
	expect(false, pulses + 4);
}
