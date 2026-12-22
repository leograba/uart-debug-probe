#include <zephyr/kernel.h>
#include <zephyr/init.h>
#include <hardware/gpio.h>
#include "fixture.h"
#include "probe.h"

/* Single-core. All transitions and ownership checks are serialized under
 * the irq lock. Nothing here waits on transport, a work queue or flash. */
struct channel {
	struct fixture config;
	struct sequence sequence;
	uint8_t owner[16];
	uint8_t applied, next, outcome, held;
	uint64_t id, last;
	int64_t due, expiry;
};
static struct channel channels[2];
static bool stopped;
static int64_t cooldown;
static const uint8_t pins[][4] = {{2, 3, 4, 5}, {10, 11, 12, 13}};

static int initialize(void)
{
	for (unsigned i = 0; i < ARRAY_SIZE(channels); i++) {
		for (unsigned j = SUPPLY_LINE; j <= STRAP_LINE; j++) {
			gpio_init(pins[i][j]);
			gpio_disable_pulls(pins[i][j]);
		}
	}
	return 0;
}
SYS_INIT(initialize, PRE_KERNEL_1, 99);

bool fixture_valid(const struct fixture *f)
{
	return f->revision && f->supply <= HIGH_TRUE && f->strap <= HIGH_TRUE && f->buttons <= 3 &&
	       f->wireless <= 1;
}

static void apply(struct channel *c, unsigned line, bool on)
{
	unsigned pin = pins[c - channels][line];
	uint8_t mode = line == SUPPLY_LINE  ? c->config.supply
		       : line == STRAP_LINE ? c->config.strap
					    : LOW_TRUE;
	bool output = mode && (line == SUPPLY_LINE || mode == HIGH_TRUE || on);
	if (output) {
		/* Preload the inactive (or requested) level before enabling drive. */
		gpio_put(pin, mode == HIGH_TRUE ? on : !on);
	}
	gpio_set_dir(pin, output);
	WRITE_BIT(c->applied, line, on);
}

/* Called only during boot or with storage reserved and outputs idle. */
void fixture_install(unsigned i, struct fixture f)
{
	if (i >= ARRAY_SIZE(channels)) {
		return;
	}
	unsigned key = irq_lock();
	if (!stopped) {
		struct channel *c = &channels[i];
		gpio_set_dir(pins[i][SUPPLY_LINE], GPIO_IN);
		gpio_set_dir(pins[i][STRAP_LINE], GPIO_IN);
		*c = (struct channel){0};
		if (fixture_valid(&f)) {
			c->config = f;
			apply(c, SUPPLY_LINE, false);
			apply(c, STRAP_LINE, false);
		}
	}
	irq_unlock(key);
}

void fixture_revoke(void)
{
	unsigned key = irq_lock();
	for (unsigned i = 0; i < ARRAY_SIZE(channels); i++) {
		channels[i].config.wireless = 0;
	}
	irq_unlock(key);
}

void fixture_shutdown(void)
{
	unsigned key = irq_lock();
	stopped = true;
	for (unsigned i = 0; i < ARRAY_SIZE(channels); i++) {
		gpio_set_dir(pins[i][SUPPLY_LINE], GPIO_IN);
		gpio_set_dir(pins[i][STRAP_LINE], GPIO_IN);
	}
	irq_unlock(key);
}

bool fixture_busy(void)
{
	for (unsigned i = 0; i < ARRAY_SIZE(channels); i++) {
		struct channel *c = &channels[i];
		if (c->expiry || c->due || c->applied) {
			return true;
		}
	}
	return stopped;
}

bool fixture_legacy_allowed(unsigned i)
{
	return !stopped && i < ARRAY_SIZE(channels) && !channels[i].expiry && !channels[i].due &&
	       k_uptime_get() >= cooldown;
}

static void advance(struct channel *c)
{
	struct transition step = c->sequence.steps[c->next++];
	apply(c, step.line, step.asserted);
	if (step.ms) {
		c->due = k_uptime_get() + step.ms;
	} else {
		c->due = 0;
		c->outcome = COMPLETED;
		if (!c->held) {
			cooldown = k_uptime_get() + 2000;
		}
		c->held = 0;
	}
}

static void cancel(struct channel *c)
{
	for (unsigned i = 0; i <= STRAP_LINE; i++) {
		if (i != SUPPLY_LINE && (c->applied & BIT(i))) {
			apply(c, i, false);
		}
	}
	c->due = 0;
	c->outcome = CANCELLED;
	if (!c->held) {
		cooldown = k_uptime_get() + 2000;
	}
	c->held = 0;
}

static void drop(struct channel *c)
{
	if (c->held) {
		cancel(c);
	}
	c->expiry = 0;
	memset(c->owner, 0, sizeof(c->owner));
}

/* A flood of commands must never push an existing deadline later. */
static int64_t armed;
static void schedule(struct k_timer *timer)
{
	int64_t earliest = INT64_MAX;
	for (unsigned i = 0; i < ARRAY_SIZE(channels); i++) {
		struct channel *c = &channels[i];
		if (c->expiry) {
			earliest = MIN(earliest, c->expiry);
		}
		if (c->due) {
			earliest = MIN(earliest, c->due);
		}
	}
	if (earliest != INT64_MAX && (!armed || earliest < armed)) {
		armed = earliest;
		k_timer_start(timer, K_MSEC(MAX(1, earliest - k_uptime_get())), K_NO_WAIT);
	}
}

static void tick(struct k_timer *timer)
{
	unsigned key = irq_lock();
	armed = 0;
	for (unsigned i = 0; !stopped && i < ARRAY_SIZE(channels); i++) {
		struct channel *c = &channels[i];
		int64_t now = k_uptime_get();
		if (c->expiry && now >= c->expiry) {
			drop(c);
		}
		if (c->due && now >= c->due) {
			advance(c);
		}
	}
	if (!stopped) {
		schedule(timer);
	}
	irq_unlock(key);
}
K_TIMER_DEFINE(clock_timer, tick, NULL);

static int execute(struct channel *c, const struct request *r, bool wifi)
{
	unsigned op = r->op;
	if (c->expiry && k_uptime_get() >= c->expiry) {
		drop(c);
	}
	if (wifi && !c->config.wireless) {
		return -EACCES;
	}
	if (op == QUERY) {
		return 0;
	}
	if (r->revision != c->config.revision) {
		return -ESTALE;
	}
	if (!c->config.revision) {
		return -EINVAL;
	}
	if (wifi && op == BREAK_LEASE) {
		return -EACCES;
	}
	if (op == BREAK_LEASE) {
		c->config.wireless = 0;
		drop(c);
		return 0;
	}
	bool token = memcmp(r->owner, (uint8_t[16]){0}, 16) != 0;
	if (c->expiry && memcmp(r->owner, c->owner, 16)) {
		return -EACCES;
	}
	if (op == CLAIM || op == RENEW) {
		if (!token || (!c->expiry && (op == RENEW || c->due))) {
			return -EBUSY;
		}
		memcpy(c->owner, r->owner, 16);
		c->expiry = k_uptime_get() + 30000;
		return 0;
	}
	if (token != !!c->expiry) {
		return -EACCES;
	}
	if (op == DROP) {
		if (!token) {
			return -EACCES;
		}
		drop(c);
		return 0;
	}
	if (!r->id || !c->config.revision) {
		return -EINVAL;
	}
	if (op == CANCEL) {
		if (!c->due || r->id != c->id) {
			return -ENOENT;
		}
		cancel(c);
		return 0;
	}
	if (r->id <= c->last) {
		return -EALREADY;
	}
	if (op == DISARM || op == RELEASE_RESET) {
		unsigned line = op == DISARM ? STRAP_LINE : RESET_LINE;
		if (!(line == STRAP_LINE ? c->config.strap : (c->config.buttons & 1))) {
			return -ENOTSUP;
		}
		if (c->due && c->held != line + 1) {
			return -EBUSY;
		}
		if (c->held) {
			apply(c, line, false);
		}
		c->due = c->held = 0;
	} else if (op == ON || op == OFF) {
		if (!c->config.supply) {
			return -ENOTSUP;
		}
		if (c->due && !c->held) {
			if (op == ON) {
				return -EBUSY;
			}
			cancel(c);
		}
		apply(c, SUPPLY_LINE, op == ON);
		/* A separate power command must not disarm a timed strap. */
		if (c->held) {
			return 0;
		}
	} else {
		if (c->due || k_uptime_get() < cooldown) {
			return -EBUSY;
		}
		struct sequence s = {0};
		if (op == HOLD || op == ARM || op == RESET_PULSE || op == BUTTON_PULSE) {
			unsigned line = op == ARM            ? STRAP_LINE
					: op == BUTTON_PULSE ? BUTTON_LINE
							     : RESET_LINE;
			if ((line == BUTTON_LINE && !(c->config.buttons & 2)) ||
			    (line == STRAP_LINE && !c->config.strap) ||
			    (line == RESET_LINE && !(c->config.buttons & 1))) {
				return -ENOTSUP;
			}
			unsigned ms = op == RESET_PULSE    ? 100
				      : op == BUTTON_PULSE ? 250
							   : r->timing.sample;
			if (!ms || ms > 60000) {
				return -EINVAL;
			}
			s.steps[0] = (struct transition){line, true, ms};
			s.steps[1] = (struct transition){line, false, 0};
			s.count = 2;
			c->held = op == HOLD || op == ARM ? line + 1 : 0;
		} else {
			if (op != CYCLE && op != RECOVER_COLD && op != RECOVER_RESET) {
				return -EINVAL;
			}
			if ((op != RECOVER_RESET && !c->config.supply) ||
			    (op != CYCLE && !c->config.strap) ||
			    (op == RECOVER_RESET && !(c->config.buttons & 1))) {
				return -ENOTSUP;
			}
			enum sequence_kind kind = op == CYCLE          ? SUPPLY_CYCLE
						  : op == RECOVER_COLD ? COLD_BOOT
								       : STRAPPED_RESET;
			if (!sequence_build(&s, kind, &r->timing)) {
				return -EINVAL;
			}
		}
		c->id = r->id;
		c->sequence = s;
		c->next = 0;
		c->outcome = RUNNING;
		advance(c);
		return 0;
	}
	c->id = r->id;
	c->outcome = COMPLETED;
	return 0;
}

int fixture_run(const struct request *r, bool wifi, struct report *out)
{
	if (r->channel >= ARRAY_SIZE(channels)) {
		return -EINVAL;
	}
	unsigned key = irq_lock();
	/* Releasing a line and renewing an existing lease must work even
	 * during the other channel's legacy pulse cooldown. Storage requires
	 * all outputs off and no owners, so these can never start new work. */
	bool write = r->op != QUERY && r->op != DROP && r->op != BREAK_LEASE && r->op != DISARM &&
		     r->op != RELEASE_RESET && r->op != RENEW && r->op != CANCEL && r->op != OFF;
	if (stopped || (write && !bridge_pulse_begin())) {
		irq_unlock(key);
		return -EBUSY;
	}
	struct channel *c = &channels[r->channel];
	int rc = execute(c, r, wifi);
	if (!rc && r->op >= ON && r->op < CANCEL) {
		c->last = r->id;
	}
	*out = (struct report){c->config,  c->id,      c->due ? MAX(0, c->due - k_uptime_get()) : 0,
			       c->outcome, c->applied, !!c->expiry,
			       c->last};
	if (r->op != QUERY && (c->expiry || c->due)) {
		schedule(&clock_timer);
	}
	if (write) {
		bridge_pulse_end();
	}
	irq_unlock(key);
	return rc;
}
