#pragma once
#include <stdbool.h>
#include <stdint.h>

#define ENTER_ROM    0u
#define GUARD_ARMED  0x47554152u
#define NORMAL_ARMED 0x4e4f524du
#define RETRY_ARMED  0x52545259u

/* A UF2 upload also uses the watchdog, with no application marker. */
static inline uint32_t recovery_marker(uint32_t previous, bool timer, bool guarded)
{
	if (timer && (previous == GUARD_ARMED || previous == RETRY_ARMED)) {
		return ENTER_ROM;
	}
	if (guarded) {
		return GUARD_ARMED;
	}
	return timer && previous == NORMAL_ARMED ? RETRY_ARMED : NORMAL_ARMED;
}

struct progress_budget {
	unsigned int missed;
	unsigned int good;
};

/* Called at 1 Hz by the timer. After twenty missed ticks, leave recovery
 * to the hardware even if a late callback arrives. */
static inline bool recovery_feed(struct progress_budget *p, bool advanced)
{
	if (p->missed >= 20) {
		return false;
	}
	if (!advanced) {
		p->good = 0;
		return ++p->missed < 20;
	}
	p->missed = 0;
	if (p->good < 300) {
		p->good++;
	}
	return true;
}
