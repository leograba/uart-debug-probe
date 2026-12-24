#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/shell/shell.h>
#include "outputs.h"
#include "probe.h"
#include "fixture.h"

/* Reset and button alternate in channel order. Never drive high. */
static uint8_t pulse_pin(unsigned line)
{
	return target_pins[line / 2][line % 2];
}

static uint8_t active_pin;

static void available(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	bridge_pulse_end();
}
K_TIMER_DEFINE(cooldown, available, NULL);

static void release_line(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	output_float(active_pin);
	k_timer_start(&cooldown, K_SECONDS(2), K_NO_WAIT);
}
K_TIMER_DEFINE(release_timer, release_line, NULL);

void pulse_release_all(void)
{
	for (size_t i = 0; i < 2 * LINK_COUNT; i++) {
		output_float(pulse_pin(i));
	}
}

int pulse_start(unsigned int line)
{
	if (line >= 2 * LINK_COUNT) {
		return -EINVAL;
	}
	unsigned int key = irq_lock();
	if (!fixture_legacy_allowed(line / 2) || !bridge_pulse_begin()) {
		irq_unlock(key);
		return -EBUSY;
	}
	active_pin = pulse_pin(line);
	output_drive(active_pin, false);
	k_timer_start(&release_timer, K_MSEC(line % 2 ? 250 : 100), K_NO_WAIT);
	irq_unlock(key);
	return 0;
}

static int pulse(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	int rc = strlen(argv[1]) == 1 ? pulse_start(argv[1][0] - '0') : -EINVAL;
	shell_print(sh, "pulse result=%d", rc);
	return rc;
}
SHELL_CMD_ARG_REGISTER(pulse, NULL, "Momentary low reset/button pairs in channel order", pulse, 2,
		       0);
