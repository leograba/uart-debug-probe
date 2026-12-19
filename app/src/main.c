#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/fatal.h>
#include <pico/bootrom.h>
#include "probe.h"

#ifdef CONFIG_PROBE_GUARDED
#include <hardware/structs/watchdog.h>
#include <zephyr/drivers/watchdog.h>

/* Independent fallback if an experiment wedges the kernel or masks
 * interrupts before the ROM timer can run. A real watchdog timeout
 * returns to BOOTSEL at the next boot, before radio initialization.
 */
static const struct device *const watchdog = DEVICE_DT_GET(DT_NODELABEL(wdt0));

static void feed_watchdog(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	(void)wdt_feed(watchdog, 0);
}
K_TIMER_DEFINE(heartbeat, feed_watchdog, NULL);

static void guard_watchdog(void)
{
	const struct wdt_timeout_cfg timeout = {
		.window.max = 7000,
		.flags = WDT_FLAG_RESET_SOC,
	};
	if ((watchdog_hw->reason & WATCHDOG_REASON_TIMER_BITS) || !device_is_ready(watchdog) ||
	    wdt_install_timeout(watchdog, &timeout) != 0 || wdt_setup(watchdog, 0)) {
		reset_usb_boot(0, 0);
	}
	k_timer_start(&heartbeat, K_SECONDS(1), K_SECONDS(1));
}
#endif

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
#ifdef CONFIG_PROBE_GUARDED
	guard_watchdog();
#endif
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
