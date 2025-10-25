#ifndef UART_DEBUG_PROBE_BRIDGE_STATE_H_
#define UART_DEBUG_PROBE_BRIDGE_STATE_H_

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

struct bridge_state {
	bool dtr_asserted;
	bool paused;
	bool active;
};

/**
 * @brief Initialize the bridge state structure.
 *
 * @param state Pointer to state object. Must not be NULL.
 */
void bridge_state_init(struct bridge_state *state);

/**
 * @brief Update the cached DTR status.
 *
 * @param state Pointer to state object. Must not be NULL.
 * @param asserted True if DTR is asserted.
 * @return true if the active state transitioned as a result of this update.
 */
bool bridge_state_set_dtr(struct bridge_state *state, bool asserted);

/**
 * @brief Request the bridge to pause or resume.
 *
 * @param state Pointer to state object. Must not be NULL.
 * @param paused True to pause, false to resume.
 * @return true if the active state transitioned as a result of this update.
 */
bool bridge_state_set_paused(struct bridge_state *state, bool paused);

/**
 * @brief Query whether the bridge should be active.
 *
 * @param state Pointer to state object. Must not be NULL.
 * @return true if the bridge should be active.
 */
bool bridge_state_is_active(const struct bridge_state *state);

#ifdef __cplusplus
}
#endif

#endif /* UART_DEBUG_PROBE_BRIDGE_STATE_H_ */
