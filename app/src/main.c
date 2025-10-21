#include <errno.h>
#include <zephyr/device.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/kernel.h>
#include <zephyr/usb/usb_device.h>
#include <uart_debug_probe/hello_message.h>

static void ensure_usb_console_ready(void)
{
	if (!IS_ENABLED(CONFIG_USB_DEVICE_STACK)) {
		return;
	}

	const struct device *const dev = DEVICE_DT_GET(DT_CHOSEN(zephyr_console));

	if (!device_is_ready(dev)) {
		return;
	}

	int err = usb_enable(NULL);

	if (err != 0 && err != -EALREADY) {
		return;
	}

	uint32_t dtr = 0U;

	while (true) {
		err = uart_line_ctrl_get(dev, UART_LINE_CTRL_DTR, &dtr);
		if (err != 0) {
			break;
		}

		if (dtr != 0U) {
			break;
		}

		k_sleep(K_MSEC(50));
	}
}

void main(void)
{
	ensure_usb_console_ready();
	printk("%s\n", udp_hello_message());
}
