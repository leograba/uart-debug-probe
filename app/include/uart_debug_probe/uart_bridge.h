#ifndef UART_DEBUG_PROBE_UART_BRIDGE_H_
#define UART_DEBUG_PROBE_UART_BRIDGE_H_

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * @brief Initialize CDC ↔ UART bridge machinery.
 *
 * This sets up interrupt handlers, ring buffers, and a monitoring thread that
 * tracks DTR changes on the CDC ACM interfaces. Call once after all UART
 * devices are ready.
 *
 * @return 0 on success, negative errno otherwise.
 */
int uart_bridge_init(void);

/**
 * @brief Pause or resume all CDC ↔ UART bridges.
 *
 * When paused, bridges stop forwarding data but continue to monitor DTR so they
 * can resume automatically when unpaused and the host has asserted DTR.
 *
 * @param paused True to pause all bridges, false to resume.
 */
void uart_bridge_set_paused(bool paused);

/**
 * @brief Query whether the bridges are globally paused.
 *
 * @return true if the bridges are paused via @ref uart_bridge_set_paused.
 */
bool uart_bridge_is_paused(void);

#ifdef __cplusplus
}
#endif

#endif /* UART_DEBUG_PROBE_UART_BRIDGE_H_ */
