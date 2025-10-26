#include <errno.h>
#include <zephyr/device.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/usb/bos.h>
#include <zephyr/usb/usbd.h>
#include <zephyr/usb/usb_ch9.h>

#include <uart_debug_probe/usb_device.h>

LOG_MODULE_REGISTER(udp_usb_device, CONFIG_UDP_USB_DEVICE_LOG_LEVEL);

static const struct device *const console_dev =
	DEVICE_DT_GET(DT_CHOSEN(zephyr_console));

USBD_DEVICE_DEFINE(udp_usbd,
		   DEVICE_DT_GET(DT_NODELABEL(zephyr_udc0)),
		   CONFIG_UDP_USBD_VID, CONFIG_UDP_USBD_PID);

USBD_DESC_LANG_DEFINE(udp_lang);
USBD_DESC_MANUFACTURER_DEFINE(udp_mfr, CONFIG_UDP_USBD_MANUFACTURER);
USBD_DESC_PRODUCT_DEFINE(udp_product, CONFIG_UDP_USBD_PRODUCT);
USBD_DESC_SERIAL_NUMBER_DEFINE(udp_sn);

USBD_DESC_CONFIG_DEFINE(fs_cfg_desc, "Full-speed configuration");
USBD_DESC_CONFIG_DEFINE(hs_cfg_desc, "High-speed configuration");

static const uint8_t udp_cfg_attributes =
	(IS_ENABLED(CONFIG_UDP_USBD_SELF_POWERED) ? USB_SCD_SELF_POWERED : 0U) |
	(IS_ENABLED(CONFIG_UDP_USBD_REMOTE_WAKEUP) ? USB_SCD_REMOTE_WAKEUP : 0U);

USBD_CONFIGURATION_DEFINE(udp_fs_config,
			  udp_cfg_attributes,
			  CONFIG_UDP_USBD_MAX_POWER,
			  &fs_cfg_desc);

USBD_CONFIGURATION_DEFINE(udp_hs_config,
			  udp_cfg_attributes,
			  CONFIG_UDP_USBD_MAX_POWER,
			  &hs_cfg_desc);

#if IS_ENABLED(CONFIG_UDP_USBD_20_EXTENSION_DESC)
static const struct usb_bos_capability_lpm udp_bos_ext = {
	.bLength = sizeof(struct usb_bos_capability_lpm),
	.bDescriptorType = USB_DESC_DEVICE_CAPABILITY,
	.bDevCapabilityType = USB_BOS_CAPABILITY_EXTENSION,
	.bmAttributes = 0UL,
};

USBD_DESC_BOS_DEFINE(udp_bos_descriptor, sizeof(udp_bos_ext), &udp_bos_ext);
#endif /* CONFIG_UDP_USBD_20_EXTENSION_DESC */

static struct usbd_context *udp_usbd_ctx;
static K_SEM_DEFINE(dtr_sem, 0, 1);

static void udp_fix_code_triple(struct usbd_context *ctx, enum usbd_speed speed)
{
	/* Multiple CDC ACM interfaces require an IAD triple */
	usbd_device_set_code_triple(ctx, speed,
				    USB_BCC_MISCELLANEOUS, 0x02, 0x01);
}

static void udp_usbd_msg_cb(struct usbd_context *const ctx,
			    const struct usbd_msg *msg)
{
	if (usbd_can_detect_vbus(ctx)) {
		if (msg->type == USBD_MSG_VBUS_READY) {
			int err = usbd_enable(ctx);

			if (err != 0) {
				LOG_ERR("Failed to enable USBD (%d)", err);
			}
		} else if (msg->type == USBD_MSG_VBUS_REMOVED) {
			int err = usbd_disable(ctx);

			if (err != 0) {
				LOG_ERR("Failed to disable USBD (%d)", err);
			}
			k_sem_reset(&dtr_sem);
		}
	}

	if (msg->type == USBD_MSG_CDC_ACM_CONTROL_LINE_STATE) {
		uint32_t dtr = 0U;

		if (uart_line_ctrl_get(msg->dev, UART_LINE_CTRL_DTR, &dtr) == 0 &&
		    dtr != 0U) {
			k_sem_give(&dtr_sem);
		}
	}

	if (msg->type == USBD_MSG_CDC_ACM_LINE_CODING) {
		uint32_t baudrate = 0U;

		if (uart_line_ctrl_get(msg->dev,
				       UART_LINE_CTRL_BAUD_RATE,
				       &baudrate) == 0) {
			LOG_INF("CDC line coding updated: %u baud", baudrate);
		}
	}
}

int udp_usb_device_init(void)
{
	int err;

	if (udp_usbd_ctx != NULL) {
		return 0;
	}

	if (!device_is_ready(console_dev)) {
		LOG_ERR("Console CDC ACM device is not ready");
		return -ENODEV;
	}

	udp_usbd_ctx = &udp_usbd;

	err = usbd_add_descriptor(udp_usbd_ctx, &udp_lang);
	if (err != 0) {
		LOG_ERR("Failed to add language descriptor (%d)", err);
		return err;
	}

	err = usbd_add_descriptor(udp_usbd_ctx, &udp_mfr);
	if (err != 0) {
		LOG_ERR("Failed to add manufacturer descriptor (%d)", err);
		return err;
	}

	err = usbd_add_descriptor(udp_usbd_ctx, &udp_product);
	if (err != 0) {
		LOG_ERR("Failed to add product descriptor (%d)", err);
		return err;
	}

	err = usbd_add_descriptor(udp_usbd_ctx, &udp_sn);
	if (err != 0) {
		LOG_ERR("Failed to add serial descriptor (%d)", err);
		return err;
	}

	enum usbd_speed caps = usbd_caps_speed(udp_usbd_ctx);

	if (caps == USBD_SPEED_HS) {
		err = usbd_add_configuration(udp_usbd_ctx, USBD_SPEED_HS,
					     &udp_hs_config);
		if (err != 0) {
			LOG_ERR("Failed to add HS configuration (%d)", err);
			return err;
		}

		err = usbd_register_all_classes(udp_usbd_ctx, USBD_SPEED_HS, 1, NULL);
		if (err != 0) {
			LOG_ERR("Failed to register HS classes (%d)", err);
			return err;
		}

		udp_fix_code_triple(udp_usbd_ctx, USBD_SPEED_HS);
	}

	err = usbd_add_configuration(udp_usbd_ctx, USBD_SPEED_FS,
				     &udp_fs_config);
	if (err != 0) {
		LOG_ERR("Failed to add FS configuration (%d)", err);
		return err;
	}

	err = usbd_register_all_classes(udp_usbd_ctx, USBD_SPEED_FS, 1, NULL);
	if (err != 0) {
		LOG_ERR("Failed to register FS classes (%d)", err);
		return err;
	}

	udp_fix_code_triple(udp_usbd_ctx, USBD_SPEED_FS);

	err = usbd_msg_register_cb(udp_usbd_ctx, udp_usbd_msg_cb);
	if (err != 0) {
		LOG_ERR("Failed to register USBD callback (%d)", err);
		return err;
	}

#if IS_ENABLED(CONFIG_UDP_USBD_20_EXTENSION_DESC)
	(void)usbd_device_set_bcd_usb(udp_usbd_ctx, USBD_SPEED_FS, 0x0201);
	if (caps == USBD_SPEED_HS) {
		(void)usbd_device_set_bcd_usb(udp_usbd_ctx, USBD_SPEED_HS, 0x0201);
	}

	err = usbd_add_descriptor(udp_usbd_ctx, &udp_bos_descriptor);
	if (err != 0) {
		LOG_ERR("Failed to add BOS descriptor (%d)", err);
		return err;
	}
#endif

	err = usbd_init(udp_usbd_ctx);
	if (err != 0) {
		LOG_ERR("Failed to initialize USBD (%d)", err);
		return err;
	}

	if (!usbd_can_detect_vbus(udp_usbd_ctx)) {
		err = usbd_enable(udp_usbd_ctx);
		if (err != 0) {
			LOG_ERR("Failed to enable USBD (%d)", err);
			return err;
		}
	}

	/* Prime the semaphore if the host already asserted DTR */
	uint32_t dtr = 0U;

	if (uart_line_ctrl_get(console_dev, UART_LINE_CTRL_DTR, &dtr) == 0 &&
	    dtr != 0U) {
		k_sem_give(&dtr_sem);
	}

	LOG_INF("USB device stack initialized");
	return 0;
}

int udp_usb_wait_for_console(k_timeout_t timeout)
{
	uint32_t dtr = 0U;

	if (!device_is_ready(console_dev)) {
		return -ENODEV;
	}

	if (uart_line_ctrl_get(console_dev, UART_LINE_CTRL_DTR, &dtr) == 0 &&
	    dtr != 0U) {
		return 0;
	}

	k_sem_reset(&dtr_sem);

	int ret = k_sem_take(&dtr_sem, timeout);

	if (ret == 0) {
		return 0;
	}

	if (ret == -EAGAIN) {
		return -EAGAIN;
	}

	return ret;
}
