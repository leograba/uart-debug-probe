#pragma once
#include <hal/uart_ll.h>
#include <hal/gpio_ll.h>
#include <soc/gpio_sig_map.h>
#include "probe.h"
typedef uart_dev_t board_uart_t;
#define UART_BATCH 128
static inline void tx_irq(board_uart_t *hw, bool on)
{
	if (on) {
		uart_ll_ena_intr_mask(hw, UART_INTR_TXFIFO_EMPTY);
	} else {
		uart_ll_disable_intr_mask(hw, UART_INTR_TXFIFO_EMPTY);
	}
}
static inline void internal_loop(board_uart_t *hw, bool on)
{
	/* Hold the pad at idle independently of the UART loopback bit.
	 * On close leave it isolated until the shifter drains. */
	gpio_dev_t *gpio = GPIO_LL_GET_HW(0);
	unsigned pin = hw == UART_LL_GET_HW(1) ? 17 : hw == UART_LL_GET_HW(2) ? 15 : 13;
	unsigned signal = hw == UART_LL_GET_HW(1)   ? U1TXD_OUT_IDX
			  : hw == UART_LL_GET_HW(2) ? U2TXD_OUT_IDX
						    : U0TXD_OUT_IDX;
	if (on) {
		gpio_ll_set_level(gpio, pin, 1);
		gpio_ll_set_output_signal_matrix_source(gpio, pin, SIG_GPIO_OUT_IDX, false);
	}
	if (!on && hw->conf0.loopback) {
		uart_ll_txfifo_rst(hw);
	}
	uart_ll_set_loop_back(hw, on);
	if (!on && uart_ll_is_tx_idle(hw)) {
		gpio_ll_set_output_signal_matrix_source(gpio, pin, signal, false);
	}
}
static inline void flush_rx(board_uart_t *hw)
{
	uart_ll_rxfifo_rst(hw);
}
static int write_uart(void *context, const uint8_t *bytes, int len)
{
	board_uart_t *hw = context;
	int n = MIN(len, (int)uart_ll_get_txfifo_len(hw));
	if (n > 0) {
		uart_ll_write_txfifo(hw, bytes, n);
	}
	return n;
}
static inline size_t receive_uart(const struct device *dev, board_uart_t *hw, uint8_t *bytes,
				  size_t size, struct counters *stats)
{
	int errors = uart_err_check(dev);
	if (errors > 0) {
		stats->overflow += !!(errors & UART_ERROR_OVERRUN);
		stats->framing += !!(errors & UART_ERROR_FRAMING);
		stats->errors += !!(errors & (UART_ERROR_PARITY | UART_BREAK));
	}
	size_t n = MIN(size, uart_ll_get_rxfifo_len(hw));
	if (n) {
		uart_ll_read_rxfifo(hw, bytes, n);
	}
	return n;
}
