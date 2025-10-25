#ifndef UART_DEBUG_PROBE_USB_DEVICE_H_
#define UART_DEBUG_PROBE_USB_DEVICE_H_

#include <zephyr/kernel.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * @brief Initialize the USB device subsystem using the next-generation
 *        Zephyr USBD stack.
 *
 * This sets up descriptors, configurations, class instances, and enables the
 * device when VBUS is present.
 *
 * @return 0 on success, negative errno otherwise.
 */
int udp_usb_device_init(void);

/**
 * @brief Block until the console CDC ACM interface has DTR asserted.
 *
 * @param timeout Timeout to wait for DTR (K_FOREVER to wait indefinitely).
 *
 * @return 0 if DTR asserted within timeout, -EAGAIN if timeout elapsed,
 *         or negative errno on other errors.
 */
int udp_usb_wait_for_console(k_timeout_t timeout);

#ifdef __cplusplus
}
#endif

#endif /* UART_DEBUG_PROBE_USB_DEVICE_H_ */
