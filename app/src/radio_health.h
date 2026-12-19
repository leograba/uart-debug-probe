#pragma once

#include <stdbool.h>
#include <stdint.h>

/* Independent of association. A missing access point is never sufficient
 * evidence of a wedged controller. Only local WHD command failures count.
 */
#define FAILED_CHECKS  3
#define HEALTHY_CHECKS 20

struct radio_health {
	uint8_t failures;
	uint8_t successes;
	bool recovery_used;
};

static inline bool radio_sample(struct radio_health *h, bool answered, bool standalone)
{
	if (answered) {
		h->failures = 0;
		if (h->successes < HEALTHY_CHECKS) {
			h->successes++;
		}
		if (h->successes == HEALTHY_CHECKS) {
			h->recovery_used = false;
		}
		return false;
	}
	h->successes = 0;
	if (h->failures < FAILED_CHECKS) {
		h->failures++;
	}
	if (h->failures < FAILED_CHECKS || !standalone || h->recovery_used) {
		return false;
	}
	h->recovery_used = true;
	return true;
}
