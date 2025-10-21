#include <zephyr/kernel.h>
#include <zephyr/console/console.h>
#include <zephyr/device.h>
#include <zephyr/drivers/gpio.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/sys/atomic.h>
#include <zephyr/sys/util.h>
#include <zephyr/usb/usb_device.h>

#include <ctype.h>
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <uart_debug_probe/hello_message.h>
#include <uart_debug_probe/loopback_cmd_parser.h>

#define LOOPBACK_THREAD_STACK_SIZE 1024
#define COMMAND_THREAD_STACK_SIZE 1024
#define LED_THREAD_STACK_SIZE 768

#define LOOPBACK_COMMAND_PRIORITY 7
#define LOOPBACK_WORK_PRIORITY 7
#define LED_THREAD_PRIORITY 8

#define LOOPBACK_SEND_INTERVAL K_SECONDS(5)
#define LOOPBACK_TIMEOUT_MS 200

static const char loopback_payload[] = "UART Debug Probe Loopback\n";
static const size_t loopback_payload_len = ARRAY_SIZE(loopback_payload) - 1U;

static const struct device *console_dev;
static const struct device *uart0_dev;
static const struct device *uart1_dev;

static struct gpio_dt_spec status_led =
	GPIO_DT_SPEC_GET_OR(DT_ALIAS(led0), gpios, {0});

static atomic_t loopback_enabled = ATOMIC_INIT(0);

static K_THREAD_STACK_DEFINE(command_thread_stack, COMMAND_THREAD_STACK_SIZE);
static K_THREAD_STACK_DEFINE(loopback_thread_stack, LOOPBACK_THREAD_STACK_SIZE);
static K_THREAD_STACK_DEFINE(led_thread_stack, LED_THREAD_STACK_SIZE);

static struct k_thread command_thread;
static struct k_thread loopback_thread;
static struct k_thread led_thread;

static void ensure_usb_console_ready(void)
{
	if (!IS_ENABLED(CONFIG_USB_DEVICE_STACK)) {
		return;
	}

	console_dev = DEVICE_DT_GET(DT_CHOSEN(zephyr_console));

	if (!device_is_ready(console_dev)) {
		return;
	}

	int err = usb_enable(NULL);

	if (err != 0 && err != -EALREADY) {
		return;
	}

	uint32_t dtr = 0U;

	while (true) {
		err = uart_line_ctrl_get(console_dev, UART_LINE_CTRL_DTR, &dtr);
		if (err != 0) {
			break;
		}

		if (dtr != 0U) {
			break;
		}

		k_sleep(K_MSEC(50));
	}
}

static void uart_flush_rx(const struct device *uart)
{
	uint8_t byte;

	while (uart_poll_in(uart, &byte) == 0) {
		continue;
	}
}

static int uart_loopback_exchange(const struct device *uart, char *rx_buffer,
				  size_t rx_len)
{
	int ret = 0;
	int64_t deadline = k_uptime_get() + LOOPBACK_TIMEOUT_MS;
	size_t received = 0;

	uart_flush_rx(uart);

	for (size_t i = 0U; i < loopback_payload_len; ++i) {
		uart_poll_out(uart, loopback_payload[i]);
	}

	while (received < rx_len) {
		uint8_t byte;

		if (uart_poll_in(uart, &byte) == 0) {
			rx_buffer[received++] = (char)byte;
			continue;
		}

		if (k_uptime_get() >= deadline) {
			ret = -ETIMEDOUT;
			break;
		}

		k_sleep(K_MSEC(1));
	}

	return ret;
}

static void loopback_report(const char *label, int ret, char *rx_buffer,
			    size_t rx_len)
{
	if (ret != 0) {
		printk("%s: ERROR (ret=%d)\n", label, ret);
		return;
	}

	if (rx_len == 0U) {
		printk("%s: (no data)\n", label);
		return;
	}

	/* Strip trailing newline characters for readability. */
	while (rx_len > 0U) {
		char last = rx_buffer[rx_len - 1U];
		if (last == '\r' || last == '\n' || last == '\0') {
			--rx_len;
			continue;
		}
		break;
	}

	rx_buffer[rx_len] = '\0';
	printk("%s: %s\n", label, rx_buffer);
}

static void loopback_worker(void *unused1, void *unused2, void *unused3)
{
	ARG_UNUSED(unused1);
	ARG_UNUSED(unused2);
	ARG_UNUSED(unused3);

	char rx_uart0[ARRAY_SIZE(loopback_payload)];
	char rx_uart1[ARRAY_SIZE(loopback_payload)];

	while (true) {
		if (!atomic_get(&loopback_enabled)) {
			k_sleep(K_MSEC(100));
			continue;
		}

		int ret0 = uart_loopback_exchange(uart0_dev, rx_uart0,
						  loopback_payload_len);
		int ret1 = uart_loopback_exchange(uart1_dev, rx_uart1,
						  loopback_payload_len);

		loopback_report("UART0", ret0, rx_uart0, loopback_payload_len);
		loopback_report("UART1", ret1, rx_uart1, loopback_payload_len);

		k_sleep(LOOPBACK_SEND_INTERVAL);
	}
}

static void blink_sequence(k_timeout_t on_time, k_timeout_t off_time)
{
	gpio_pin_set_dt(&status_led, 1);
	k_sleep(on_time);
	gpio_pin_set_dt(&status_led, 0);
	k_sleep(off_time);
}

static void led_pattern_thread(void *unused1, void *unused2, void *unused3)
{
	ARG_UNUSED(unused1);
	ARG_UNUSED(unused2);
	ARG_UNUSED(unused3);

	if (status_led.port == NULL) {
		return;
	}

	if (!device_is_ready(status_led.port)) {
		return;
	}

	if (gpio_pin_configure_dt(&status_led, GPIO_OUTPUT_INACTIVE) != 0) {
		return;
	}

	while (true) {
		if (!atomic_get(&loopback_enabled)) {
			gpio_pin_set_dt(&status_led, 0);
			k_sleep(K_MSEC(200));
			continue;
		}

		for (int i = 0; i < 3; ++i) {
			blink_sequence(K_MSEC(120), K_MSEC(120));
		}

		for (int i = 0; i < 3; ++i) {
			blink_sequence(K_MSEC(350), K_MSEC(300));
		}

		k_sleep(K_MSEC(600));
	}
}

static void loopback_set_enabled(bool enable)
{
	bool was_enabled = atomic_get(&loopback_enabled) != 0;

	if (enable == was_enabled) {
		printk("Loopback test mode is already %s.\n",
		       enable ? "enabled" : "disabled");
		return;
	}

	if (enable) {
		uart_flush_rx(uart0_dev);
		uart_flush_rx(uart1_dev);
		atomic_set(&loopback_enabled, 1);
		printk("Loopback test mode enabled.\n");
	} else {
		atomic_set(&loopback_enabled, 0);
		printk("Loopback test mode disabled.\n");
	}
}

static void process_command(enum loopback_cmd cmd)
{
	switch (cmd) {
	case LOOPBACK_CMD_ENABLE:
		loopback_set_enabled(true);
		break;
	case LOOPBACK_CMD_DISABLE:
		loopback_set_enabled(false);
		break;
	case LOOPBACK_CMD_NONE:
	default:
		break;
	}
}

static void command_thread_fn(void *unused1, void *unused2, void *unused3)
{
	ARG_UNUSED(unused1);
	ARG_UNUSED(unused2);
	ARG_UNUSED(unused3);

	struct loopback_cmd_parser parser;

	loopback_cmd_parser_init(&parser);

	while (true) {
		int ch = console_getchar();

		if (ch < 0) {
			continue;
		}

		enum loopback_cmd cmd =
			loopback_cmd_parser_feed(&parser, (char)ch);

		if (cmd != LOOPBACK_CMD_NONE) {
			process_command(cmd);
		}
	}
}

#ifdef __GNUC__
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wmain"
#endif
void main(void)
{
	ensure_usb_console_ready();

	uart0_dev = DEVICE_DT_GET(DT_NODELABEL(uart0));
	uart1_dev = DEVICE_DT_GET(DT_NODELABEL(uart1));

	if (!device_is_ready(uart0_dev) || !device_is_ready(uart1_dev)) {
		printk("UART hardware not ready.\n");
		return;
	}

	printk("%s\n", udp_hello_message());
	printk("Type 'loopback on' to enter loopback test mode, 'loopback off' to exit.\n");

    int console_rc = console_init();

    if (console_rc != 0) {
        printk("Console init failed: %d\n", console_rc);
    }

	k_thread_create(&loopback_thread, loopback_thread_stack,
			K_THREAD_STACK_SIZEOF(loopback_thread_stack),
			loopback_worker, NULL, NULL, NULL,
			LOOPBACK_WORK_PRIORITY, 0, K_NO_WAIT);

	k_thread_name_set(&loopback_thread, "loopback");

	k_thread_create(&command_thread, command_thread_stack,
			K_THREAD_STACK_SIZEOF(command_thread_stack),
			command_thread_fn, NULL, NULL, NULL,
			LOOPBACK_COMMAND_PRIORITY, 0, K_NO_WAIT);

	k_thread_name_set(&command_thread, "loopback_cmd");

	k_thread_create(&led_thread, led_thread_stack,
			K_THREAD_STACK_SIZEOF(led_thread_stack),
			led_pattern_thread, NULL, NULL, NULL,
			LED_THREAD_PRIORITY, 0, K_NO_WAIT);

	k_thread_name_set(&led_thread, "loopback_led");
}
#ifdef __GNUC__
#pragma GCC diagnostic pop
#endif
