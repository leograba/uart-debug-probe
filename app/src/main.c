#include <zephyr/kernel.h>
#include <zephyr/fatal.h>
#include <zephyr/sys/reboot.h>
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

/* A fatal fault may have already masked the timer interrupt. */
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	ARG_UNUSED(reason);
	ARG_UNUSED(esf);
	if (IS_ENABLED(CONFIG_PROBE_GUARDED)) {
		reset_usb_boot(0, 0);
	}
	sys_reboot(SYS_REBOOT_COLD);
}

int main(void)
{
#ifdef CONFIG_PROBE_GUARDED
	k_timer_start(&recovery, K_SECONDS(60), K_NO_WAIT);
#endif
	int err = bridge_init();
	if (!err) {
		err = probe_usb_start();
	}
	if (err) {
		/* Avoid an inaccessible device or a persistent initialization loop. */
		reset_usb_boot(0, 0);
	}
	return 0;
}
