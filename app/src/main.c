#include <zephyr/kernel.h>
#include <pico/bootrom.h>
#include "probe.h"

#ifdef CONFIG_PROBE_GUARDED
/* Expiry runs from the clock interrupt, independent of USB and the workqueue. */
static void return_to_rom(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	reset_usb_boot(0, 0);
}
K_TIMER_DEFINE(recovery, return_to_rom, NULL);
#endif

int main(void)
{
#ifdef CONFIG_PROBE_GUARDED
	k_timer_start(&recovery, K_SECONDS(60), K_NO_WAIT);
#endif
	int err = bridge_init();
	if (!err) {
		err = probe_usb_start();
	}
	return err;
}
