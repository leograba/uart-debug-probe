#include <uart_debug_probe/bridge_state.h>

#include <stddef.h>

static bool compute_active(const struct bridge_state *state)
{
	return state->dtr_asserted && !state->paused;
}

void bridge_state_init(struct bridge_state *state)
{
	if (state == NULL) {
		return;
	}

	state->dtr_asserted = false;
	state->paused = false;
	state->active = false;
}

bool bridge_state_set_dtr(struct bridge_state *state, bool asserted)
{
	if (state == NULL) {
		return false;
	}

	if (state->dtr_asserted == asserted) {
		return false;
	}

	state->dtr_asserted = asserted;

	bool new_active = compute_active(state);

	if (state->active == new_active) {
		return false;
	}

	state->active = new_active;
	return true;
}

bool bridge_state_set_paused(struct bridge_state *state, bool paused)
{
	if (state == NULL) {
		return false;
	}

	if (state->paused == paused) {
		return false;
	}

	state->paused = paused;

	bool new_active = compute_active(state);

	if (state->active == new_active) {
		return false;
	}

	state->active = new_active;
	return true;
}

bool bridge_state_is_active(const struct bridge_state *state)
{
	if (state == NULL) {
		return false;
	}

	return state->active;
}
