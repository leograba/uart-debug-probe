#pragma once
#include "sequence.h"

enum polarity {
	ABSENT,
	LOW_TRUE,
	HIGH_TRUE
};
struct fixture {
	uint32_t revision;
	uint8_t supply, strap, wireless, buttons; /* bit 0 reset, bit 1 power button */
};

enum operation {
	QUERY,
	ON,
	OFF,
	CYCLE,
	ARM,
	DISARM,
	HOLD,
	RELEASE_RESET,
	RESET_PULSE,
	BUTTON_PULSE,
	RECOVER_COLD,
	RECOVER_RESET,
	CANCEL,
	CLAIM,
	RENEW,
	DROP,
	BREAK_LEASE,
};
enum outcome {
	NONE,
	RUNNING,
	COMPLETED,
	CANCELLED
};

struct request {
	uint64_t id;
	uint8_t owner[16];
	uint32_t revision;
	struct timing timing;
	uint8_t channel, op;
};

struct report {
	struct fixture config;
	uint64_t id;
	uint32_t remaining_ms;
	uint8_t outcome, applied;
	bool leased;
	uint64_t last;
};

bool fixture_valid(const struct fixture *config);
void fixture_install(unsigned int channel, struct fixture config);
void fixture_revoke(void);
void fixture_shutdown(void);
bool fixture_busy(void);
bool fixture_legacy_allowed(unsigned int channel);
int fixture_run(const struct request *req, bool wireless, struct report *out);
