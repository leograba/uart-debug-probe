#include <zephyr/ztest.h>

#include <uart_debug_probe/bridge_state.h>

ZTEST(bridge_state, test_initial_state_inactive)
{
	struct bridge_state state;

	bridge_state_init(&state);

	zassert_false(bridge_state_is_active(&state), "Bridge should start inactive");
}

ZTEST(bridge_state, test_active_when_dtr_asserted)
{
	struct bridge_state state;

	bridge_state_init(&state);
	bool changed = bridge_state_set_dtr(&state, true);

	zassert_true(changed, "State change expected when DTR asserted");
	zassert_true(bridge_state_is_active(&state), "Bridge should become active when DTR asserted");
}

ZTEST(bridge_state, test_paused_disables_active)
{
	struct bridge_state state;

	bridge_state_init(&state);
	bridge_state_set_dtr(&state, true);
	zassert_true(bridge_state_is_active(&state), "Bridge should be active before pause");

	bool changed = bridge_state_set_paused(&state, true);

	zassert_true(changed, "State change expected when paused");
	zassert_false(bridge_state_is_active(&state), "Bridge should be inactive while paused");
}

ZTEST(bridge_state, test_resume_requires_dtr)
{
	struct bridge_state state;

	bridge_state_init(&state);
	bridge_state_set_dtr(&state, true);
	bridge_state_set_paused(&state, true);
	zassert_false(bridge_state_is_active(&state), "Bridge should be inactive after pause");

	bool changed = bridge_state_set_paused(&state, false);

	zassert_true(changed, "State change expected when unpausing");
	zassert_true(bridge_state_is_active(&state),
		     "Bridge should resume when unpaused with DTR asserted");
}

ZTEST(bridge_state, test_duplicate_updates_no_transition)
{
	struct bridge_state state;

	bridge_state_init(&state);
	zassert_false(bridge_state_set_dtr(&state, false),
		      "Setting DTR to initial value should not report a transition");

	zassert_true(bridge_state_set_dtr(&state, true),
		     "First assertion should activate the bridge");
	zassert_true(bridge_state_is_active(&state),
		     "Bridge should remain active after first assertion");

	zassert_false(bridge_state_set_dtr(&state, true),
		      "Duplicate DTR assertion must not report a state change");
	zassert_true(bridge_state_is_active(&state),
		     "Bridge should stay active after duplicate assertion");
}

ZTEST(bridge_state, test_pause_without_dtr_keeps_inactive)
{
	struct bridge_state state;

	bridge_state_init(&state);

	zassert_false(bridge_state_set_paused(&state, true),
		      "Pausing an already inactive bridge should not trigger a transition");
	zassert_false(bridge_state_is_active(&state),
		      "Bridge must remain inactive when paused before DTR assertion");
}

ZTEST(bridge_state, test_null_pointer_calls_are_noops)
{
	zassert_false(bridge_state_set_dtr(NULL, true),
		      "NULL state pointer must not report a transition");
	zassert_false(bridge_state_set_paused(NULL, true),
		      "NULL state pointer must not report a transition");
	zassert_false(bridge_state_is_active(NULL),
		      "NULL state pointer must appear inactive");
}

ZTEST_SUITE(bridge_state, NULL, NULL, NULL, NULL, NULL);
