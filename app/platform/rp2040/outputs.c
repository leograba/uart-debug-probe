#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <hardware/gpio.h>
#include "outputs.h"

static int outputs_init(void)
{
	for (unsigned i = 0; i < LINK_COUNT; i++) {
		for (unsigned j = RESET_LINE; j <= STRAP_LINE; j++) {
			gpio_init(target_pins[i][j]);
			gpio_disable_pulls(target_pins[i][j]);
		}
	}
	return 0;
}
SYS_INIT(outputs_init, PRE_KERNEL_1, 99);

void output_float(unsigned pin)
{
	gpio_set_dir(pin, GPIO_IN);
}

void output_drive(unsigned pin, bool level)
{
	gpio_put(pin, level);
	gpio_set_dir(pin, GPIO_OUT);
}
