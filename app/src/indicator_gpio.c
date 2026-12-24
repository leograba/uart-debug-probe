#include <zephyr/drivers/gpio.h>
#include "indicator.h"

static const struct gpio_dt_spec led = GPIO_DT_SPEC_GET(DT_ALIAS(led0), gpios);

int indicator_init_off(void)
{
	if (!gpio_is_ready_dt(&led)) {
		return -ENODEV;
	}
	return gpio_pin_configure_dt(&led, GPIO_OUTPUT_INACTIVE);
}

int indicator_write(bool on, enum radio_light light)
{
	ARG_UNUSED(light);
	return gpio_pin_set_dt(&led, on);
}
