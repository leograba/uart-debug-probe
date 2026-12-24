#include <zephyr/drivers/uart.h>
#include <zephyr/kernel.h>

/* Prototype fixed 64-byte records: channel, sequence, 62 data bytes.
 * A host stops and retries the experiment on loss of framing. */
void multiplex(const struct device **phys, const struct device *usb, uint8_t ready)
{
	uint8_t frame[64];
	size_t used = 0;
	int64_t deadline = 0;
	while (true) {
		if (uart_poll_in(usb, frame + used)) {
			if (used && k_uptime_get() >= deadline) {
				used = 0;
			}
			k_usleep(200);
			continue;
		}
		if (!used) {
			deadline = k_uptime_get() + 100;
		}
		if (++used < sizeof(frame)) {
			continue;
		}
		used = 0;
		if (frame[0] == 3) {
			frame[2] = ready;
		} else if (frame[0] < 3) {
			const struct device *uart = phys[(frame[0] + 1) % 3];
			if (ready != 7) {
				return;
			}
			for (int i = 2; i < sizeof(frame); i++) {
				uart_poll_out(uart, frame[i]);
			}
			deadline = k_uptime_get() + 100;
			for (int i = 2; i < sizeof(frame); i++) {
				while (uart_poll_in(uart, frame + i)) {
					if (k_uptime_get() >= deadline) {
						return;
					}
					k_usleep(100);
				}
			}
		} else {
			continue;
		}
		for (int i = 0; i < sizeof(frame); i++) {
			uart_poll_out(usb, frame[i]);
		}
	}
}
