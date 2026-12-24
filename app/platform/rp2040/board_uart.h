#pragma once
#include <hardware/structs/uart.h>
#include "probe.h"

typedef uart_hw_t board_uart_t;
#define UART_BATCH 32

static inline void tx_irq(board_uart_t *hw, bool on)
{
	if (on) {
		hw->imsc |= UART_UARTIMSC_TXIM_BITS;
	} else {
		hw->imsc &= ~UART_UARTIMSC_TXIM_BITS;
	}
}
static inline void internal_loop(board_uart_t *hw, bool on)
{
	if (on) {
		hw->cr |= UART_UARTCR_LBE_BITS;
	} else {
		hw->cr &= ~UART_UARTCR_LBE_BITS;
	}
}
static inline void flush_rx(board_uart_t *hw)
{
	for (int i = 0; i < UART_BATCH && !(hw->fr & UART_UARTFR_RXFE_BITS); i++) {
		(void)hw->dr;
	}
	hw->rsr = 0;
}
static int write_uart(void *context, const uint8_t *bytes, int len)
{
	board_uart_t *hw = context;
	int n = 0;
	while (n < len && !(hw->fr & UART_UARTFR_TXFF_BITS)) {
		hw->dr = bytes[n++];
	}
	return n;
}
static inline size_t receive_uart(const struct device *dev, board_uart_t *hw, uint8_t *bytes,
				  size_t size, struct counters *stats)
{
	ARG_UNUSED(dev);
	size_t n = 0;
	while (n < size && !(hw->fr & UART_UARTFR_RXFE_BITS)) {
		uint32_t word = hw->dr;
		stats->overflow += !!(word & UART_UARTDR_OE_BITS);
		stats->framing += !!(word & UART_UARTDR_FE_BITS);
		stats->errors += !!(word & (UART_UARTDR_PE_BITS | UART_UARTDR_BE_BITS));
		bytes[n++] = (uint8_t)word;
	}
	return n;
}
