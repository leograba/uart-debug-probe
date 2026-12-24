#include <zephyr/drivers/led_strip.h>
#include "indicator.h"
static const struct device *const strip = DEVICE_DT_GET(DT_ALIAS(led_strip));
int indicator_write(bool on, enum radio_light light)
{
	if (!device_is_ready(strip)) {
		return -ENODEV;
	}
	struct led_rgb color = {0};
	if (on) {
		switch (light) {
		case RADIO_JOIN:
			color.b = 10;
			break;
		case RADIO_RETRY:
			color.r = 12;
			break;
		case RADIO_IDLE:
			color.b = 5;
			break;
		case RADIO_BUSY:
			color.g = 8;
			break;
		default:
			color.g = color.b = 6;
			break;
		}
	}
	return led_strip_update_rgb(strip, &color, 1);
}
int indicator_init_off(void)
{
	return indicator_write(false, RADIO_DARK);
}
