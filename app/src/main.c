#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/fatal.h>
#include <pico/bootrom.h>
#include "probe.h"

/* Expiry runs from the clock interrupt, independent of USB and the workqueue. */
static void return_to_rom(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	reset_usb_boot(0, 0);
}
K_TIMER_DEFINE(recovery, return_to_rom, NULL);

/* Arm before AIROC brings up the module during device initialization. */
static int arm_recovery(void)
{
	k_timer_start(&recovery, K_SECONDS(60), K_NO_WAIT);
	return 0;
}
SYS_INIT(arm_recovery, POST_KERNEL, 0);

/* A fatal fault may have already masked the timer interrupt. */
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	ARG_UNUSED(reason);
	ARG_UNUSED(esf);
	/* Enter ROM on either image instead of repeatedly booting a faulty image. */
	reset_usb_boot(0, 0);
}

int main(void)
{
	int err = bridge_init();
	if (!err) {
		wireless_start();
		err = probe_usb_start();
	}
	if (err) {
		/* Avoid an inaccessible device or a persistent initialization loop. */
		reset_usb_boot(0, 0);
	}
	/* Normal firmware needs the deadline only during startup. */
	if (!IS_ENABLED(CONFIG_PROBE_GUARDED)) {
		k_timer_stop(&recovery);
	}
	return 0;
}
