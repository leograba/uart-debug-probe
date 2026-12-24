#include <zephyr/kernel.h>
#include <esp_rom_sys.h>
#include <soc/rtc_cntl_reg.h>

/* Always exercise the download path before trying the OTG controller. */
static void enter_download(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	/* The OTG mux survives a warm reboot. Give the PHY back to ROM Serial/JTAG. */
	REG_CLR_BIT(RTC_CNTL_USB_CONF_REG, RTC_CNTL_SW_HW_USB_PHY_SEL | RTC_CNTL_SW_USB_PHY_SEL);
	REG_SET_BIT(RTC_CNTL_OPTION1_REG, RTC_CNTL_FORCE_DOWNLOAD_BOOT);
	esp_rom_software_reset_system();
}

K_TIMER_DEFINE(guard, enter_download, NULL);

int main(void)
{
#ifdef CONFIG_USB_DEVICE_STACK_NEXT
	extern void experiment(void);
	k_timer_start(&guard, K_SECONDS(40), K_NO_WAIT);
	experiment();
#else
	k_timer_start(&guard, K_SECONDS(10), K_NO_WAIT);
#endif
	return 0;
}
