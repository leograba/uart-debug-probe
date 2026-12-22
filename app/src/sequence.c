#include "sequence.h"

/* Compile before taking ownership or touching any GPIO. Each delay follows
 * its transition. A terminal transition has no delay and releases the strap.
 */
bool sequence_build(struct sequence *s, enum sequence_kind kind, const struct timing *t)
{
	s->count = 0;
	if (kind == COLD_BOOT || kind == SUPPLY_CYCLE) {
		if (t->discharge < 100 || t->discharge > 10000) {
			return false;
		}
	} else if (kind != STRAPPED_RESET || t->discharge) {
		return false;
	}
	if (kind == SUPPLY_CYCLE) {
		if (t->setup || t->sample) {
			return false;
		}
		s->steps[0] = (struct transition){SUPPLY_LINE, false, t->discharge};
		s->steps[1] = (struct transition){SUPPLY_LINE, true, 0};
		s->count = 2;
		return true;
	}
	if (!t->setup || t->setup > 5000 || !t->sample || t->sample > 30000) {
		return false;
	}
	struct transition arm = {STRAP_LINE, true, t->setup};
	if (kind == COLD_BOOT) {
		s->steps[0] = (struct transition){SUPPLY_LINE, false, t->discharge};
		s->steps[1] = arm;
		s->steps[2] = (struct transition){SUPPLY_LINE, true, t->sample};
	} else {
		s->steps[0] = arm;
		s->steps[1] = (struct transition){RESET_LINE, true, 100};
		s->steps[2] = (struct transition){RESET_LINE, false, t->sample};
	}
	s->steps[3] = (struct transition){STRAP_LINE, false, 0};
	s->count = 4;
	return true;
}
