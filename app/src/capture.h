#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define TRIGGER_MAX 32
struct capture {
	uint8_t *data;
	size_t capacity, next, used, length, contiguous;
	uint8_t pattern[TRIGGER_MAX];
	bool matched, wrapped;
};

static inline size_t capture_index(const struct capture *c, size_t offset)
{
	return (c->next + c->capacity - c->used + offset) % c->capacity;
}

/* Match against the retained suffix, including overlaps and wraparound. */
static inline void capture_push(struct capture *c, uint8_t b)
{
	if (c->matched) {
		return;
	}
	c->data[c->next] = b;
	c->next = (c->next + 1) % c->capacity;
	if (c->used < c->capacity) {
		c->used++;
	} else {
		c->wrapped = true;
	}
	if (c->contiguous < TRIGGER_MAX) {
		c->contiguous++;
	}
	if (!c->length || c->contiguous < c->length || b != c->pattern[c->length - 1]) {
		return;
	}
	size_t start = capture_index(c, c->used - c->length);
	size_t n = c->capacity - start;
	if (n > c->length) {
		n = c->length;
	}
	c->matched = !memcmp(c->data + start, c->pattern, n) &&
		     !memcmp(c->data, c->pattern + n, c->length - n);
}
