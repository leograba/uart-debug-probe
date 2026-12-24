#include <zephyr/sys/ring_buffer.h>
#include <zephyr/kernel.h>
#include <zephyr/drivers/uart.h>
#include <zephyr/usb/usbd.h>
#include <zephyr/usb/usb_ch9.h>
#include <hal/uart_ll.h>

/* Local lab descriptors only. Never distribute this experimental identity. */
USBD_DEVICE_DEFINE(lab, DEVICE_DT_GET(DT_NODELABEL(zephyr_udc0)), 0x1209, 0x0001);
USBD_DESC_LANG_DEFINE(lang);
USBD_DESC_MANUFACTURER_DEFINE(manufacturer, "tznprobe");
USBD_DESC_PRODUCT_DEFINE(product, "S3 transport experiment");
USBD_DESC_SERIAL_NUMBER_DEFINE(serial);
USBD_CONFIGURATION_DEFINE(config, 0, 50, NULL);

static uint8_t mask;
RING_BUF_DECLARE(channel_c, 2048);

static struct net_buf *read_data(const struct usbd_context *ctx, const struct usb_setup_packet *s)
{
	uint16_t size = MIN(s->wLength, 64);
	if (!size || s->wIndex > 1) {
		return NULL;
	}
	struct net_buf *buf = usbd_ep_ctrl_data_in_alloc(ctx, size);
	if (buf) {
		if (!s->wIndex) {
			net_buf_add_u8(buf, mask);
		} else {
			buf->len = ring_buf_get(&channel_c, buf->data, size);
		}
	}
	return buf;
}

static int write_data(const struct usbd_context *ctx, const struct usb_setup_packet *s,
		      const struct net_buf *buf)
{
	if (s->wIndex != 1 || !buf || buf->len > ring_buf_space_get(&channel_c)) {
		return -EINVAL;
	}
	ring_buf_put(&channel_c, buf->data, buf->len);
	return 0;
}
USBD_VREQUEST_DEFINE(request, 0x51, read_data, write_data);

void experiment(void)
{
	const struct device *phys[] = {DEVICE_DT_GET(DT_NODELABEL(uart0)),
				       DEVICE_DT_GET(DT_NODELABEL(uart1)),
				       DEVICE_DT_GET(DT_NODELABEL(uart2))};
#ifndef BULK
	const struct device *cdc[] = {
		DEVICE_DT_GET(DT_NODELABEL(cdc_a)),
#ifndef MUX
		DEVICE_DT_GET(DT_NODELABEL(cdc_b)),
#if DT_NODE_EXISTS(DT_NODELABEL(cdc_c))
		DEVICE_DT_GET(DT_NODELABEL(cdc_c)),
#endif
#endif
	};
#endif
	for (int i = 0; i < 3; i++) {
		if (!device_is_ready(phys[i])) {
			continue;
		}
		uart_ll_set_loop_back(UART_LL_GET_HW(i), true);
		k_msleep(5);
		uart_ll_rxfifo_rst(UART_LL_GET_HW(i));
		unsigned char ch;
		uart_poll_out(phys[i], 0x41 + i);
		k_msleep(3);
		if (!uart_poll_in(phys[i], &ch) && ch == 0x41 + i) {
			mask |= BIT(i);
		}
	}
	struct usbd_desc_node *descs[] = {&lang, &manufacturer, &product, &serial};
	for (int i = 0; i < ARRAY_SIZE(descs); i++) {
		if (usbd_add_descriptor(&lab, descs[i])) {
			return;
		}
	}
	if (usbd_add_configuration(&lab, USBD_SPEED_FS, &config) ||
	    usbd_register_all_classes(&lab, USBD_SPEED_FS, 1, NULL) ||
	    usbd_device_register_vreq(&lab, &request)) {
		return;
	}
	usbd_device_set_code_triple(&lab, USBD_SPEED_FS, USB_BCC_MISCELLANEOUS, 2, 1);
	if (usbd_init(&lab) || usbd_enable(&lab)) {
		return;
	}
#ifdef BULK
	return;
#elif defined(MUX)
	extern void multiplex(const struct device **phys, const struct device *usb, uint8_t ready);
	multiplex(phys, cdc[0], mask);
#else
	while (true) {
		for (int i = 0; i < ARRAY_SIZE(cdc); i++) {
			unsigned char ch;
			for (int j = 0; j < 64 && !uart_poll_in(cdc[i], &ch); j++) {
				uart_poll_out(cdc[i], ch);
			}
		}
		k_msleep(1);
	}
#endif
}
