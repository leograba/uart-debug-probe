#include <zephyr/kernel.h>
#include "indicator.h"

/* Alternate on/off durations. Include the 600 ms inter-pattern pause
 * in the final off interval so there is no redundant GPIO transaction.
 */
static const uint16_t durations_ms[] = {
	120, 120, 120, 120, 120, 120, 350, 300, 350, 300, 350, 300 + 600,
};
static K_SEM_DEFINE(changed, 0, 1);
static atomic_t enabled, network_light;

static const uint16_t radio_timings[][4] = {
	[RADIO_JOIN] = {400, 600},
	[RADIO_RETRY] = {100, 150, 100, 1650},
	[RADIO_IDLE] = {75, 4925},
	[RADIO_BUSY] = {75, 925},
};

void indicator_network(enum radio_light light)
{
	if (atomic_set(&network_light, light) != light && !atomic_get(&enabled)) {
		k_sem_give(&changed);
	}
}
static struct indicator_status state = {.result = -EAGAIN};

void indicator_enable(bool active)
{
	atomic_set(&enabled, active);
	k_sem_give(&changed);
}

struct indicator_status indicator_snapshot(void)
{
	unsigned int key = irq_lock();
	struct indicator_status copy = state;
	irq_unlock(key);
	return copy;
}

static int record(int result, bool on)
{
	unsigned int key = irq_lock();
	state.result = result;
	if (result) {
		state.errors++;
	} else {
		state.on = on;
		state.pulses += on;
	}
	irq_unlock(key);
	return result;
}

static void blink(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);

	bool retry = false;
	while (true) {
		/* Recover to a known off state after any failed write. */
		if (record(indicator_init_off(), false)) {
			k_sleep(K_SECONDS(1));
			continue;
		}
		if (retry) {
			/* Avoid a tight loop if only output writes are failing. */
			k_sleep(K_SECONDS(1));
			retry = false;
		}
		/* Clear stale wakeups before sampling the latest requests. A
		 * transition during the GPIO write interrupts the ensuing wait. */
		k_sem_take(&changed, K_NO_WAIT);
		enum radio_light radio = atomic_get(&network_light);
		bool diagnostic = atomic_get(&enabled);
		if (!diagnostic && !radio) {
			k_sem_take(&changed, K_FOREVER);
			continue;
		}
		const uint16_t *timings = diagnostic ? durations_ms : radio_timings[radio];
		size_t count =
			diagnostic ? ARRAY_SIZE(durations_ms) : (radio == RADIO_RETRY ? 4 : 2);
		for (size_t phase = 0;; phase = (phase + 1) % count) {
			bool on = phase % 2 == 0;
			if (record(indicator_write(on, diagnostic ? RADIO_DARK : radio), on)) {
				retry = true;
				break;
			}
			if (k_sem_take(&changed, K_MSEC(timings[phase])) == 0) {
				break;
			}
		}
	}
}
K_THREAD_DEFINE(indicator_worker, 2048, blink, NULL, NULL, NULL, 8, 0, 0);
