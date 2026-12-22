#include <zephyr/ztest.h>
#include "sequence.h"

ZTEST_SUITE(sequence, NULL, NULL, NULL, NULL, NULL);

ZTEST(sequence, test_cold_boot)
{
	struct sequence s;
	struct timing t = {1000, 100, 3000};
	zassert_true(sequence_build(&s, COLD_BOOT, &t));
	zassert_equal(s.count, 4);
	zassert_equal(s.steps[0].line, SUPPLY_LINE);
	zassert_false(s.steps[0].asserted);
	zassert_equal(s.steps[0].ms, 1000);
	zassert_equal(s.steps[1].line, STRAP_LINE);
	zassert_true(s.steps[1].asserted);
	zassert_equal(s.steps[1].ms, 100);
	zassert_equal(s.steps[2].line, SUPPLY_LINE);
	zassert_true(s.steps[2].asserted);
	zassert_equal(s.steps[2].ms, 3000);
	zassert_equal(s.steps[3].line, STRAP_LINE);
	zassert_false(s.steps[3].asserted);
	zassert_equal(s.steps[3].ms, 0);
}

ZTEST(sequence, test_reset_never_switches_supply)
{
	struct sequence s;
	struct timing t = {0, 100, 3000};
	zassert_true(sequence_build(&s, STRAPPED_RESET, &t));
	zassert_equal(s.count, 4);
	zassert_equal(s.steps[0].line, STRAP_LINE);
	zassert_equal(s.steps[1].line, RESET_LINE);
	zassert_equal(s.steps[1].ms, 100);
	zassert_equal(s.steps[2].line, RESET_LINE);
	zassert_false(s.steps[2].asserted);
	zassert_equal(s.steps[3].line, STRAP_LINE);
	zassert_false(s.steps[3].asserted);
	t.discharge = 1;
	zassert_false(sequence_build(&s, STRAPPED_RESET, &t));
	zassert_equal(s.count, 0);
}

ZTEST(sequence, test_reject_bad_timings)
{
	struct sequence s;
	struct timing t = {99, 1, 1};
	zassert_false(sequence_build(&s, COLD_BOOT, &t));
	t.discharge = 100;
	t.sample = 30001;
	zassert_false(sequence_build(&s, COLD_BOOT, &t));
	t.sample = 1;
	t.setup = 5001;
	zassert_false(sequence_build(&s, COLD_BOOT, &t));
	zassert_false(sequence_build(&s, 255, &t));
}

ZTEST(sequence, test_cycle)
{
	struct sequence s;
	struct timing t = {10000, 0, 0};
	zassert_true(sequence_build(&s, SUPPLY_CYCLE, &t));
	zassert_equal(s.count, 2);
	zassert_equal(s.steps[0].ms, 10000);
	zassert_true(s.steps[1].asserted);
	t.discharge++;
	zassert_false(sequence_build(&s, SUPPLY_CYCLE, &t));
}
