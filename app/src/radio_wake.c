#include <zephyr/kernel.h>
#include <hardware/gpio.h>
#include <whd.h>
#include <whd_int.h>
#include <whd_thread.h>
#include "probe.h"

/* The AIROC driver temporarily switches GP24 from edge-triggered host
 * wake to PIO data around every SPI transfer. The pinned driver
 * programs a falling edge (CY_WIFI_HOST_WAKE_IRQ_EVENT). A low held
 * across that switch can go unserviced. Only notify the existing WHD
 * worker. Never change the mux or perform bus transactions in this ISR.
 */
#define HOST_WAKE DT_GPIO_PIN(DT_INST(0, infineon_airoc_wifi), wifi_host_wake_gpios)
BUILD_ASSERT(HOST_WAKE == 24);
extern whd_interface_t airoc_wifi_get_whd_interface(void);
static atomic_t notifications;

static void check_wake(struct k_timer *timer)
{
	ARG_UNUSED(timer);
	static bool pending;
	bool asserted = gpio_get_function(HOST_WAKE) == GPIO_FUNC_SIO && !gpio_get(HOST_WAKE);
	if (pending && asserted) {
		whd_interface_t interface = airoc_wifi_get_whd_interface();
		if (interface && interface->whd_driver) {
			atomic_inc(&notifications);
			whd_thread_notify_irq(interface->whd_driver);
		}
	}
	pending = asserted;
}
K_TIMER_DEFINE(wake_check, check_wake, NULL);

void radio_wake_start(void)
{
	k_timer_start(&wake_check, K_MSEC(100), K_MSEC(100));
}

uint32_t radio_notifications(void)
{
	return atomic_get(&notifications);
}
