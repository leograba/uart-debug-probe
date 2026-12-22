#pragma once
#include <stdbool.h>
#include <stdint.h>

enum fixture_line {
	RESET_LINE,
	BUTTON_LINE,
	SUPPLY_LINE,
	STRAP_LINE
};
enum sequence_kind {
	COLD_BOOT,
	STRAPPED_RESET,
	SUPPLY_CYCLE
};
struct timing {
	uint16_t discharge, setup, sample;
};
struct transition {
	enum fixture_line line;
	bool asserted;
	uint16_t ms;
};
struct sequence {
	struct transition steps[4];
	uint8_t count;
};

bool sequence_build(struct sequence *s, enum sequence_kind kind, const struct timing *t);
