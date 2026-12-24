#include <zephyr/kernel.h>
#include <zephyr/drivers/watchdog.h>
#include <zephyr/fatal.h>
#include <esp_rom_sys.h>
#include <soc/rtc_cntl_reg.h>
#include <soc/usb_reg.h>
#ifndef SOC_DPORT_USB_BASE
#define SOC_DPORT_USB_BASE DT_REG_ADDR(DT_NODELABEL(usb_otg))
#endif
#include "probe.h"
#include "mux.h"
#include "fixture.h"
#include "recovery.h"

static const struct device *const wdt = DEVICE_DT_GET(DT_NODELABEL(wdt0));
static int channel;
static atomic_t progressed;
static bool recovered;

bool probe_recovered(void)
{
	return recovered;
}
void radio_wake_start(void)
{
}
uint32_t radio_notifications(void)
{
	return 0;
}

void probe_restart(bool download)
{
	irq_lock();
	fixture_shutdown();
	pulse_release_all();
	if (probe_usb_seen()) {
		REG_SET_BIT(USB_DCTL_REG, USB_SFTDISCON);
		esp_rom_delay_us(30000);
	}
	REG_CLR_BIT(RTC_CNTL_USB_CONF_REG, RTC_CNTL_SW_HW_USB_PHY_SEL | RTC_CNTL_SW_USB_PHY_SEL);
	if (download) {
		REG_SET_BIT(RTC_CNTL_OPTION1_REG, RTC_CNTL_FORCE_DOWNLOAD_BOOT);
	} else {
		REG_CLR_BIT(RTC_CNTL_OPTION1_REG, RTC_CNTL_FORCE_DOWNLOAD_BOOT);
	}
	esp_rom_software_reset_system();
}
void k_sys_fatal_error_handler(unsigned int reason, const struct arch_esf *esf)
{
	ARG_UNUSED(reason);
	ARG_UNUSED(esf);
	probe_restart(IS_ENABLED(CONFIG_PROBE_GUARDED));
}
static void expire(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	probe_restart(true);
}
K_TIMER_DEFINE(recovery, expire, NULL);

static void progress(struct k_work *work)
{
	ARG_UNUSED(work);
	atomic_set(&progressed, 1);
}
K_WORK_DEFINE(progress_check, progress);

static void check(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	static struct progress_budget budget;
	if (!recovery_feed(&budget, atomic_clear(&progressed)) || wdt_feed(wdt, channel)) {
		probe_restart(IS_ENABLED(CONFIG_PROBE_GUARDED));
	}
}
K_TIMER_DEFINE(heartbeat, check, NULL);
extern int outputs_init(void);
int main(void)
{
	soc_reset_reason_t reason = esp_rom_get_reset_reason(0);
	recovered = reason == RESET_REASON_CORE_MWDT0 || reason == RESET_REASON_CORE_MWDT1 ||
		    reason == RESET_REASON_CORE_RTC_WDT || reason == RESET_REASON_SYS_RTC_WDT ||
		    reason == RESET_REASON_CPU0_MWDT0 || reason == RESET_REASON_CPU0_MWDT1;
	if (recovered && IS_ENABLED(CONFIG_PROBE_GUARDED)) {
		probe_restart(true);
	}
	k_timer_start(&recovery, K_SECONDS(90), K_NO_WAIT);
	const struct wdt_timeout_cfg cfg = {.window.max = 7000, .flags = WDT_FLAG_RESET_SOC};
	if (!device_is_ready(wdt) || (channel = wdt_install_timeout(wdt, &cfg)) < 0 ||
	    wdt_setup(wdt, 0) || outputs_init() || bridge_init() || mux_start()) {
		probe_restart(true);
	}
	k_timer_start(&heartbeat, K_SECONDS(1), K_SECONDS(1));
	wireless_start();
	if (probe_usb_start()) {
		probe_restart(true);
	}
	if (!IS_ENABLED(CONFIG_PROBE_GUARDED)) {
		k_timer_stop(&recovery);
	}
	k_thread_priority_set(k_current_get(), K_LOWEST_APPLICATION_THREAD_PRIO);
	for (;;) {
		k_work_submit(&progress_check);
		k_sleep(K_MSEC(400));
	}
}
