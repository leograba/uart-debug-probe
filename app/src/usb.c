#include <zephyr/usb/usbd.h>
#include <zephyr/usb/usb_ch9.h>
#include <zephyr/sys/atomic.h>
#include "probe.h"

USBD_DEVICE_DEFINE(probe_usb, DEVICE_DT_GET(DT_NODELABEL(zephyr_udc0)), CONFIG_PROBE_VID,
		   CONFIG_PROBE_PID);
USBD_DESC_LANG_DEFINE(lang);
USBD_DESC_MANUFACTURER_DEFINE(manufacturer, CONFIG_PROBE_MANUFACTURER);
USBD_DESC_PRODUCT_DEFINE(product, CONFIG_PROBE_PRODUCT);
USBD_DESC_SERIAL_NUMBER_DEFINE(serial);
USBD_DESC_CONFIG_DEFINE(description, "Probe console and target UARTs");
/* bMaxPower is in 2 mA units. Budget for the always-awake S3 radio. */
USBD_CONFIGURATION_DEFINE(config, 0, IS_ENABLED(CONFIG_SOC_ESP32S3_PROCPU) ? 250 : 50,
			  &description);
static atomic_t configured, usb_seen;

bool probe_usb_seen(void)
{
	return atomic_get(&usb_seen);
}

bool probe_configured(void)
{
	return atomic_get(&configured) != 0;
}

static void notify(struct usbd_context *ctx, const struct usbd_msg *msg)
{
	switch (msg->type) {
	case USBD_MSG_VBUS_READY:
		(void)usbd_enable(ctx);
		break;
	case USBD_MSG_SUSPEND:
		/* A separately powered Pico W can see suspend instead of VBUS loss.
		 * Stop jumper transmissions but preserve USB configuration for resume.
		 */
		if (bridge_snapshot(0, false).mode == EXTERNAL) {
			(void)bridge_mode(LIVE);
		}
		break;
	case USBD_MSG_VBUS_REMOVED:
		(void)usbd_disable(ctx);
		__fallthrough;
	case USBD_MSG_RESET:
	case USBD_MSG_STACK_ERROR:
	case USBD_MSG_UDC_ERROR:
		atomic_clear(&configured);
		bridge_disconnect();
		break;
	case USBD_MSG_CONFIGURATION:
		atomic_set(&usb_seen, 1);
		atomic_set(&configured, msg->status != 0);
		if (!msg->status) {
			bridge_disconnect();
		}
		break;
	case USBD_MSG_CDC_ACM_LINE_CODING:
	case USBD_MSG_CDC_ACM_CONTROL_LINE_STATE:
		bridge_line_changed(msg->dev, msg->type == USBD_MSG_CDC_ACM_CONTROL_LINE_STATE);
		break;
	default:
		break;
	}
}

int probe_usb_start(void)
{
	struct usbd_desc_node *descriptors[] = {&lang, &manufacturer, &product, &serial};
	struct usbd_context *ctx = &probe_usb;

	for (size_t i = 0; i < ARRAY_SIZE(descriptors); i++) {
		int err = usbd_add_descriptor(ctx, descriptors[i]);
		if (err) {
			return err;
		}
	}
	int err = usbd_add_configuration(ctx, USBD_SPEED_FS, &config);
	if (!err) {
		err = usbd_register_all_classes(ctx, USBD_SPEED_FS, 1, NULL);
	}
	if (!err) {
		usbd_device_set_code_triple(ctx, USBD_SPEED_FS, USB_BCC_MISCELLANEOUS, 2, 1);
		err = usbd_msg_register_cb(ctx, notify);
	}
	if (!err) {
		err = usbd_init(ctx);
	}
	if (!err && !usbd_can_detect_vbus(ctx)) {
		err = usbd_enable(ctx);
	}
	return err;
}
