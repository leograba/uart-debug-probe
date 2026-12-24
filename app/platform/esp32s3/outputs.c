#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <zephyr/drivers/gpio.h>
#include <hal/gpio_ll.h>
#include "outputs.h"

/* All target control lines are on gpio0. Pin configuration may require
 * driver locks so do it before starting any control service. */
int outputs_init(void)
{
	const struct device *bank = DEVICE_DT_GET(DT_NODELABEL(gpio0));
	if (!device_is_ready(bank)) {
		return -ENODEV;
	}
	for (unsigned i = 0; i < LINK_COUNT; i++) {
		for (unsigned j = RESET_LINE; j <= STRAP_LINE; j++) {
			int rc = gpio_pin_configure(bank, target_pins[i][j], GPIO_INPUT);
			if (rc) {
				return rc;
			}
		}
	}
	return 0;
}

void output_float(unsigned pin)
{
	gpio_ll_output_disable(GPIO_LL_GET_HW(0), pin);
}

void output_drive(unsigned pin, bool level)
{
	gpio_ll_set_level(GPIO_LL_GET_HW(0), pin, level);
	gpio_ll_output_enable(GPIO_LL_GET_HW(0), pin);
}
