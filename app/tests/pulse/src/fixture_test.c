#include <zephyr/ztest.h>
#include "fixture.h"
#include "probe.h"

extern uint32_t driving, high;
#define SUPPLY_B BIT(LINK_COUNT == 3 ? 10 : 12)
#define STRAP_B  BIT(LINK_COUNT == 3 ? 11 : 13)

static struct request req;
static struct report result;

static int send_op(unsigned int op)
{
	req.op = op;
	req.id++;
	return fixture_run(&req, true, &result);
}

static void prepare(void *unused)
{
	ARG_UNUSED(unused);
	req = (struct request){.channel = 1, .revision = 42};
	fixture_install(1, (struct fixture){42, LOW_TRUE, HIGH_TRUE, 1, 1});
}

static void cleanup(void *unused)
{
	ARG_UNUSED(unused);
	k_sleep(K_MSEC(2100));
	fixture_install(1, (struct fixture){0});
	high = 0;
}

ZTEST_SUITE(fixture, NULL, NULL, prepare, cleanup, NULL);

ZTEST(fixture, test_off_and_host_loss)
{
	zassert_equal(driving, SUPPLY_B | STRAP_B);
	zassert_equal(high, SUPPLY_B);
	zassert_ok(send_op(ON));
	zassert_equal(high, 0);
	req.timing.sample = 200;
	zassert_ok(send_op(ARM));
	zassert_equal(high, STRAP_B);
	zassert_true(fixture_busy());
	k_sleep(K_MSEC(230));
	zassert_equal(high, 0);
	zassert_ok(send_op(QUERY));
	zassert_equal(result.applied, BIT(SUPPLY_LINE));
	zassert_ok(send_op(OFF));
	zassert_equal(high, SUPPLY_B);
}

ZTEST(fixture, test_lease_and_legacy)
{
	req.owner[0] = 9;
	zassert_ok(send_op(CLAIM));
	zassert_false(fixture_legacy_allowed(1));
	zassert_true(fixture_legacy_allowed(0));
	zassert_equal(pulse_start(2), -EBUSY);
	req.owner[0] = 10;
	zassert_equal(send_op(ON), -EACCES);
	zassert_equal(send_op(BREAK_LEASE), -EACCES);
	req.owner[0] = 9;
	zassert_ok(send_op(RENEW));
	zassert_ok(send_op(DROP));
	zassert_true(fixture_legacy_allowed(1));
}

ZTEST(fixture, test_cancel_during_discharge)
{
	req.timing = (struct timing){150, 80, 120};
	zassert_ok(send_op(RECOVER_COLD));
	zassert_equal(result.outcome, RUNNING);
	req.op = CANCEL;
	zassert_ok(fixture_run(&req, true, &result));
	zassert_equal(result.outcome, CANCELLED);
	k_sleep(K_MSEC(400));
	zassert_equal(high, SUPPLY_B);
	zassert_equal(result.applied, 0);
}

ZTEST(fixture, test_cold_boot_without_host)
{
	req.timing = (struct timing){150, 80, 120};
	zassert_ok(send_op(RECOVER_COLD));
	zassert_equal(high, SUPPLY_B);
	k_sleep(K_MSEC(180));
	zassert_equal(high, SUPPLY_B | STRAP_B);
	k_sleep(K_MSEC(80));
	zassert_equal(high, STRAP_B);
	k_sleep(K_MSEC(130));
	zassert_equal(high, 0);
	zassert_ok(send_op(QUERY));
	zassert_equal(result.outcome, COMPLETED);
	zassert_equal(result.applied, BIT(SUPPLY_LINE));
	zassert_ok(send_op(OFF));
}

ZTEST(fixture, test_binding)
{
	req.revision++;
	zassert_equal(send_op(ON), -ESTALE);
	fixture_install(1, (struct fixture){43, HIGH_TRUE, LOW_TRUE, 0, 1});
	zassert_equal(send_op(ON), -EACCES);
	zassert_equal(driving, SUPPLY_B);
	zassert_equal(high, 0);
	req.op = ARM;
	req.timing.sample = 100;
	zassert_ok(fixture_run(&req, false, &result));
	zassert_equal(driving, SUPPLY_B | STRAP_B);
	k_sleep(K_MSEC(130));
	zassert_equal(driving, SUPPLY_B);
}

ZTEST(fixture, test_held_strap_survives_separate_power_command)
{
	req.timing.sample = 200;
	zassert_ok(send_op(ARM));
	uint64_t original = req.id;
	zassert_ok(send_op(ON));
	zassert_equal(result.applied, BIT(STRAP_LINE) | BIT(SUPPLY_LINE));
	zassert_equal(result.last, req.id);
	zassert_equal(result.id, original);
	zassert_ok(send_op(OFF));
	req.id--;
	req.op = ON;
	zassert_equal(fixture_run(&req, true, &result), -EALREADY);
	k_sleep(K_MSEC(240));
	zassert_ok(send_op(QUERY));
	zassert_equal(result.applied, 0);
}

ZTEST(fixture, test_lost_worker_releases_only_temporary_signals)
{
	req.owner[1] = 42;
	zassert_ok(send_op(CLAIM));
	zassert_ok(send_op(ON));
	req.timing.sample = 60000;
	zassert_ok(send_op(ARM));
	k_sleep(K_SECONDS(31));
	zassert_ok(send_op(QUERY));
	zassert_false(result.leased);
	zassert_equal(result.outcome, CANCELLED);
	zassert_equal(result.applied, BIT(SUPPLY_LINE));
	zassert_equal(send_op(RENEW), -EBUSY);
	req.owner[1] = 0;
	zassert_ok(send_op(OFF));
}

#include "control.h"
ZTEST(fixture, test_frames)
{
	uint8_t in[CONTROL_REQUEST] = {'T', 'P', '2', 1, ON, 0, 42, 0, 0, 0, 1};
	uint8_t out[CONTROL_REPLY];
	control_frame(in, true, out);
	zassert_equal(out[3], 0);
	zassert_equal(out[25], BIT(SUPPLY_LINE));
	zassert_equal(out[28], 1);
	control_frame(in, false, out);
	zassert_equal(out[3], EALREADY);
	in[4] = OFF;
	in[10] = 2;
	in[5] = 16;
	control_frame(in, false, out);
	zassert_equal(out[3], EINVAL);
	in[5] = BIT(SUPPLY_LINE);
	control_frame(in, false, out);
	zassert_equal(out[3], ESTALE);
	in[40] = 1;
	in[48] = 42;
	control_frame(in, false, out);
	zassert_equal(out[36], 42);
	zassert_equal(out[3], 0);
	zassert_equal(out[25], 0);
}

ZTEST(fixture, test_safety_release_during_legacy_pulse)
{
	req.timing.sample = 5000;
	zassert_ok(send_op(ARM));
	zassert_ok(pulse_start(0));
	zassert_ok(send_op(DISARM));
	zassert_equal(high, SUPPLY_B);
	k_sleep(K_MSEC(200));
}

ZTEST(fixture, test_grants)
{
	zassert_equal(send_op(BUTTON_PULSE), -ENOTSUP);
	req.channel = req.revision = 0;
	req.owner[0] = 1;
	req.op = CLAIM;
	zassert_equal(fixture_run(&req, false, &result), -EINVAL);
}

ZTEST(fixture, test_third_channel_bounds_and_isolation)
{
	req.channel = 2;
#if LINK_COUNT == 3
	fixture_install(2, (struct fixture){42, HIGH_TRUE, LOW_TRUE, 1, 3});
	zassert_ok(send_op(ON));
	zassert_equal(driving, SUPPLY_B | STRAP_B | BIT(2));
	zassert_equal(high, SUPPLY_B | BIT(2));
	req.channel = 1;
	zassert_ok(send_op(QUERY));
	zassert_equal(result.applied, 0);
	req.channel = 2;
	zassert_ok(send_op(OFF));
	fixture_install(2, (struct fixture){0});
	req.channel++;
#endif
	zassert_equal(send_op(QUERY), -EINVAL);
	zassert_equal(driving, SUPPLY_B | STRAP_B);
}
