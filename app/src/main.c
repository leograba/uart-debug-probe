#include <zephyr/init.h>
#include <zephyr/kernel.h>
#include <zephyr/fatal.h>
#include <zephyr/sys/reboot.h>
#include <pico/bootrom.h>
#include "probe.h"
#include "fixture.h"

#include "recovery.h"
#include <hardware/structs/watchdog.h>
#include <zephyr/drivers/watchdog.h>

/* A low-priority thread submits a job to the queue that runs CDC.
 * Progress requires both ordinary scheduling and a working queue. */
static const struct device *const watchdog = DEVICE_DT_GET(DT_NODELABEL(wdt0));
static atomic_t progressed;

static void acknowledge(struct k_work *work)
{
	ARG_UNUSED(work);
	atomic_set(&progressed, 1);
}
K_WORK_DEFINE(progress_check, acknowledge);
static bool recovered;

bool probe_recovered(void)
{
	return recovered;
}

static void feed_watchdog(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	static struct progress_budget progress;
	if (!recovery_feed(&progress, atomic_clear(&progressed))) {
		fixture_shutdown();
		pulse_release_all();
		return;
	}
	if (wdt_feed(watchdog, 0)) {
		probe_restart(true);
	}
	if (recovered && progress.good == 300 && watchdog_hw->scratch[1] == RETRY_ARMED) {
		watchdog_hw->scratch[1] = NORMAL_ARMED;
	}
}
K_TIMER_DEFINE(heartbeat, feed_watchdog, NULL);

static void guard_watchdog(void)
{
	const struct wdt_timeout_cfg timeout = {
		.window.max = 7000,
		.flags = WDT_FLAG_RESET_SOC,
	};
	uint32_t marker = recovery_marker(watchdog_hw->scratch[1],
					  watchdog_hw->reason & WATCHDOG_REASON_TIMER_BITS,
					  IS_ENABLED(CONFIG_PROBE_GUARDED));
	recovered = marker == RETRY_ARMED;
	if (marker == ENTER_ROM || !device_is_ready(watchdog) ||
	    wdt_install_timeout(watchdog, &timeout) != 0 || wdt_setup(watchdog, 0)) {
		probe_restart(true);
	}
	watchdog_hw->scratch[1] = marker;
	k_timer_start(&heartbeat, K_SECONDS(1), K_SECONDS(1));
}

void probe_restart(bool bootsel)
{
	irq_lock();
	fixture_shutdown();
	pulse_release_all();
	watchdog_hw->scratch[1] = 0;
	if (bootsel) {
		reset_usb_boot(0, 0);
	}
	sys_reboot(SYS_REBOOT_COLD);
}

/* Expiry runs from the clock interrupt, independent of USB and the workqueue. */
static void return_to_rom(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	probe_restart(true);
}
K_TIMER_DEFINE(recovery, return_to_rom, NULL);

/* Arm before AIROC brings up the module during device initialization. */
static int arm_recovery(void)
{
	k_timer_start(&recovery, K_SECONDS(60), K_NO_WAIT);
	guard_watchdog();
	return 0;
}
SYS_INIT(arm_recovery, POST_KERNEL, 0);

/* A fatal fault may have already masked the timer interrupt. */
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	ARG_UNUSED(reason);
	ARG_UNUSED(esf);
	/* Enter ROM on either image instead of repeatedly booting a faulty image. */
	probe_restart(true);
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
		probe_restart(true);
	}
	/* Normal firmware needs the deadline only during startup. */
	if (!IS_ENABLED(CONFIG_PROBE_GUARDED)) {
		k_timer_stop(&recovery);
	}
	k_thread_priority_set(k_current_get(), K_LOWEST_APPLICATION_THREAD_PRIO);
	while (true) {
		(void)k_work_submit(&progress_check);
		k_sleep(K_MSEC(400));
	}
}
