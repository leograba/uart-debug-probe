#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/shell/shell.h>
#include <hardware/gpio.h>
#include "probe.h"
#include "fixture.h"

/* UART0 reset, power button, UART1 reset, power button. Never drive high.
 * One global reservation covers both USB and wireless callers. */
static const uint8_t pins[] = {2, 3, 10, 11};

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
	gpio_set_dir(active_pin, GPIO_IN);
	k_timer_start(&cooldown, K_SECONDS(2), K_NO_WAIT);
}
K_TIMER_DEFINE(release_timer, release_line, NULL);

void pulse_release_all(void)
{
	for (size_t i = 0; i < ARRAY_SIZE(pins); i++) {
		gpio_set_dir(pins[i], GPIO_IN);
	}
}

static int pulse_init(void)
{
	for (size_t i = 0; i < ARRAY_SIZE(pins); i++) {
		gpio_init(pins[i]);
		gpio_disable_pulls(pins[i]);
	}
	return 0;
}
SYS_INIT(pulse_init, PRE_KERNEL_1, 99);

int pulse_start(unsigned int line)
{
	if (line >= ARRAY_SIZE(pins)) {
		return -EINVAL;
	}
	unsigned int key = irq_lock();
	if (!fixture_legacy_allowed(line / 2) || !bridge_pulse_begin()) {
		irq_unlock(key);
		return -EBUSY;
	}
	active_pin = pins[line];
	gpio_put(active_pin, false);
	gpio_set_dir(active_pin, GPIO_OUT);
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
SHELL_CMD_ARG_REGISTER(pulse, NULL, "Momentary low 0/1 UART0 reset/button, 2/3 UART1", pulse, 2, 0);
