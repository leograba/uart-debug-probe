#include <zephyr/ztest.h>
#include <hardware/gpio.h>
#include "probe.h"

static bool reserved;
uint32_t initialized, floating, driving, high;

void gpio_init(unsigned int pin)
{
	initialized |= BIT(pin);
}

void gpio_disable_pulls(unsigned int pin)
{
	floating |= BIT(pin);
}

void gpio_set_dir(unsigned int pin, bool output)
{
	if (output) {
		driving |= BIT(pin);
	} else {
		driving &= ~BIT(pin);
	}
}

void gpio_put(unsigned int pin, bool value)
{
	if (value) {
		high |= BIT(pin);
	} else {
		high &= ~BIT(pin);
	}
}

bool bridge_pulse_begin(void)
{
	if (reserved) {
		return false;
	}
	reserved = true;
	return true;
}
void bridge_pulse_end(void)
{
	reserved = false;
}

ZTEST(pulse, test_pins_timer_and_cooldown)
{
#if LINK_COUNT == 3
	const uint8_t pins[] = {4, 5, 8, 9, 12, 1};
	zassert_equal(initialized, BIT(1) | BIT(2) | GENMASK(12, 4) | BIT(21));
#else
	const uint8_t pins[] = {2, 3, 10, 11};
	zassert_equal(initialized,
		      BIT(2) | BIT(3) | BIT(4) | BIT(5) | BIT(10) | BIT(11) | BIT(12) | BIT(13));
#endif
	zassert_equal(floating, initialized);
	zassert_equal(pulse_start(ARRAY_SIZE(pins)), -EINVAL);
	zassert_equal(driving, 0);
	for (size_t i = 0; i < ARRAY_SIZE(pins); i++) {
		zassert_ok(pulse_start(i));
		zassert_equal(driving, BIT(pins[i]));
		zassert_equal(pulse_start((i + 1) % ARRAY_SIZE(pins)), -EBUSY);
		k_sleep(K_MSEC(i % 2 ? 220 : 70));
		zassert_equal(driving, BIT(pins[i]));
		k_sleep(K_MSEC(70));
		zassert_equal(driving, 0);
		zassert_equal(high, 0);
		zassert_equal(pulse_start(i), -EBUSY);
		k_sleep(K_MSEC(2050));
		zassert_false(reserved);
	}
	zassert_ok(pulse_start(0));
	pulse_release_all();
	zassert_equal(driving, 0);
}
ZTEST_SUITE(pulse, NULL, NULL, NULL, NULL, NULL);
