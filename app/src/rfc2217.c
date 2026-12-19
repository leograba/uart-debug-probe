#include <errno.h>
#include "rfc2217.h"

enum {
	DATA,
	COMMAND,
	OPTION,
	SUB,
	SUB_IAC,
	SKIP,
	SKIP_IAC
};
enum {
	BINARY = 0,
	ECHO = 1,
	SGA = 3,
	COM = 44,
	SE = 240,
	SB = 250,
	WILL,
	WONT,
	DO,
	DONT,
	IAC
};

size_t rfc_escape(uint8_t *out, const uint8_t *src, size_t len)
{
	size_t n = 0;
	for (size_t i = 0; i < len; ++i) {
		out[n++] = src[i];
		if (src[i] == IAC) {
			out[n++] = IAC;
		}
	}
	return n;
}

bool rfc_ready(const struct rfc2217 *r)
{
	return r->peer_com && r->com && r->peer_binary && r->binary;
}

static void offer(struct rfc2217 *r, uint8_t verb, uint8_t option)
{
	r->reply[r->length++] = IAC;
	r->reply[r->length++] = verb;
	r->reply[r->length++] = option;
}

static int negotiate(struct rfc2217 *r, uint8_t opt)
{
	bool peer = r->verb == WILL || r->verb == WONT;
	if (r->verb == DONT || r->verb == WONT) {
		return opt == COM || opt == BINARY ? -EPROTO : 0;
	}
	if (opt == COM) {
		bool first = !r->com && !r->peer_com;
		bool *side = peer ? &r->peer_com : &r->com;
		if (!*side) {
			offer(r, peer ? DO : WILL, opt);
			*side = true;
		}
		if (first) {
			if (!r->peer_binary) {
				offer(r, DO, BINARY);
			}
			if (!r->binary) {
				offer(r, WILL, BINARY);
			}
		}
	} else if (opt == BINARY) {
		/* A response to our own request must not trigger a negotiation loop. */
		if (!r->com && !r->peer_com) {
			offer(r, peer ? DO : WILL, BINARY);
		}
		if (peer) {
			r->peer_binary = true;
		} else {
			r->binary = true;
		}
	} else if (opt == SGA || (opt == ECHO && !peer)) {
		offer(r, peer ? DO : WILL, opt);
	} else {
		offer(r, peer ? DONT : WONT, opt);
	}
	return 0;
}

static uint8_t set_control(struct rfc2217 *r, uint8_t value)
{
	/* This board routes TX/RX only. DTR and RTS are virtual. */
	if (value <= 3) {
		return 1;
	}
	if (value <= 6) {
		return 6;
	}
	if (value <= 9) {
		if (value != 7) {
			r->dtr = value == 8;
		}
		return r->dtr ? 8 : 9;
	}
	if (value <= 12) {
		if (value != 10) {
			r->rts = value == 11;
		}
		return r->rts ? 11 : 12;
	}
	return 14;
}

static int subcommand(struct rfc2217 *r, unsigned int port, serial_control control)
{
	if (r->count < 2 || !r->com || !r->peer_com) {
		return -EPROTO;
	}
	uint8_t cmd = r->sub[1];
	uint8_t width = cmd == BAUD ? 4 : 1;
	if (cmd == SUSPEND || cmd == RESUME) {
		r->paused = cmd == SUSPEND;
		return 0;
	}
	if (cmd < BAUD || cmd > PURGE) {
		return 0;
	}
	if (r->count != 2 + width) {
		return -EPROTO;
	}
	uint32_t value = 0;
	for (int i = 0; i < width; i++) {
		value = (value << 8) | r->sub[2 + i];
	}
	if (cmd == CONTROL) {
		value = set_control(r, value);
	} else if (cmd == LINE_MASK || cmd == MODEM_MASK) {
		value = 0;
	} else if (cmd == LINE_STATE || cmd == MODEM_STATE) {
		return 0;
	} else {
		value = control(port, cmd, value);
	}
	offer(r, SB, COM);
	r->reply[r->length++] = cmd + 100;
	for (int i = width; i > 0; i--) {
		uint8_t b = value >> ((i - 1) * 8);
		r->length += rfc_escape(r->reply + r->length, &b, 1);
	}
	r->reply[r->length++] = IAC;
	r->reply[r->length++] = SE;
	return 0;
}

int rfc_feed(struct rfc2217 *r, uint8_t byte, unsigned int port, serial_control control)
{
	r->length = 0;
	switch (r->state) {
	case DATA:
		if (byte != IAC) {
			return rfc_ready(r) ? 1 : -EPROTO;
		}
		r->state = COMMAND;
		break;
	case COMMAND:
		r->state = DATA;
		if (byte == IAC) {
			return rfc_ready(r) ? 1 : -EPROTO;
		}
		if (byte == SB) {
			r->state = SUB;
			r->count = 0;
		} else if (byte >= WILL && byte <= DONT) {
			r->verb = byte;
			r->state = OPTION;
		}
		break;
	case OPTION:
		r->state = DATA;
		return negotiate(r, byte);
	case SUB_IAC:
		if (byte == SE) {
			r->state = DATA;
			return subcommand(r, port, control);
		}
		if (byte != IAC || r->count == sizeof(r->sub)) {
			return -EPROTO;
		}
		r->state = SUB;
		r->sub[r->count++] = byte;
		break;
	case SUB:
		if (byte == IAC) {
			r->state = SUB_IAC;
		} else if (r->count == 0 && byte != COM) {
			r->state = SKIP;
		} else if (r->count == sizeof(r->sub)) {
			return -EPROTO;
		} else {
			r->sub[r->count++] = byte;
		}
		break;
	case SKIP:
		if (byte == IAC) {
			r->state = SKIP_IAC;
		}
		break;
	case SKIP_IAC:
		r->state = byte == SE ? DATA : SKIP;
		break;
	}
	return 0;
}
