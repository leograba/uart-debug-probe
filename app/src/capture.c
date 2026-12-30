#include <zephyr/kernel.h>
#include <zephyr/shell/shell.h>
#include <zephyr/sys/util.h>
#include <zephyr/shell/shell_string_conv.h>
#include <zephyr/random/random.h>
#include "probe.h"
#include "capture.h"

#define CAPACITY (1024 * 1024)
#define CHUNK    256
BUILD_ASSERT(CONFIG_ESP_SPIRAM_SIZE == 8388608);
static uint8_t storage[LINK_COUNT][CAPACITY] __attribute__((section(".ext_ram.bss.capture")));
struct recorder {
	struct capture log;
	uint32_t generation;
	bool active, lost, gap;
};
static struct recorder records[LINK_COUNT];
static K_MUTEX_DEFINE(lock);

/* Only thread context accesses PSRAM. Drain a bounded snapshot per pass. */
static void drain(unsigned int i, bool stop)
{
	struct recorder *r = &records[i];
	if (!r->active) {
		return;
	}
	if (stop) {
		bridge_record(i, false);
	}
	uint8_t bytes[CHUNK];
	for (int j = 0; j < 4; j++) {
		struct boundaries boundary;
		unsigned int pos = 0;
		size_t n = bridge_drain(i, bytes, sizeof(bytes), &r->lost, &r->gap, &boundary);
		for (size_t k = 0; k < n; k++) {
			if (pos < boundary.count && k == boundary.at[pos]) {
				pos++;
				r->log.contiguous = 0;
			}
			capture_push(&r->log, bytes[k]);
		}
		if (n < CHUNK || r->log.matched) {
			break;
		}
	}
	if (r->log.matched || r->lost || stop) {
		if (!stop) {
			bridge_record(i, false);
		}
		r->active = false;
	}
}

static void worker(void *a, void *b, void *c)
{
	while (true) {
		k_mutex_lock(&lock, K_FOREVER);
		for (unsigned int i = 0; i < LINK_COUNT; i++) {
			drain(i, false);
		}
		k_mutex_unlock(&lock);
		k_sleep(K_MSEC(10));
	}
}
K_THREAD_DEFINE(recorder_thread, 2048, worker, NULL, NULL, NULL, 7, 0, 0);

static bool number(const char *s, uint32_t *out)
{
	int err = 0;
	unsigned long value = shell_strtoul(s, 10, &err);
	if (err || !*s || *s == '-' || value > UINT32_MAX) {
		return false;
	}
	*out = value;
	return true;
}

static int control(const struct shell *sh, size_t argc, char **argv)
{
	uint32_t i, generation, offset;
	if (!number(argv[1], &i) || i >= LINK_COUNT) {
		shell_print(sh, "capture:error channel");
		return -EINVAL;
	}
	struct recorder *r = &records[i];
	const char *op = argv[2];
	char reply[CHUNK * 2 + 1] = {0};
	int rc = -EINVAL;
	k_mutex_lock(&lock, K_FOREVER);
	if (!strcmp(op, "start") && (argc == 3 || argc == 4)) {
		struct capture fresh = {.data = storage[i], .capacity = CAPACITY};
		if (argc == 4) {
			size_t len = strlen(argv[3]);
			if (!len || len % 2 || len > 2 * TRIGGER_MAX ||
			    !hex2bin(argv[3], len, fresh.pattern, TRIGGER_MAX)) {
				goto done;
			}
			fresh.length = len / 2;
		}
		if (r->active || r->log.data) {
			rc = -EBUSY;
		} else if (!(rc = bridge_record(i, true))) {
			r->generation = sys_rand32_get();
			r->log = fresh;
			r->active = true;
		}
	} else if (argc == 3 && !strcmp(op, "stop")) {
		drain(i, true);
		rc = 0;
	} else if (argc == 3 && !strcmp(op, "clear")) {
		drain(i, true);
		bridge_scrub(i);
		r->log = (struct capture){0};
		r->lost = r->gap = false;
		rc = 0;
	} else if (argc == 3 && !strcmp(op, "status")) {
		rc = 0;
	} else if (argc == 5 && !strcmp(op, "read") && !r->active && number(argv[3], &generation) &&
		   generation == r->generation && number(argv[4], &offset) &&
		   offset < r->log.used) {
		uint8_t chunk[CHUNK];
		size_t n = MIN(CHUNK, r->log.used - offset);
		for (size_t k = 0; k < n; k++) {
			chunk[k] = r->log.data[capture_index(&r->log, offset + k)];
		}
		bin2hex(chunk, n, reply, sizeof(reply));
		rc = 0;
	}
done:;
	bool gap = r->gap, active = r->active, lost = r->lost, wrapped = r->log.wrapped;
	bool matched = r->log.matched, present = r->log.data != NULL;
	size_t used = r->log.used;
	generation = r->generation;
	k_mutex_unlock(&lock);
	if (!rc && !strcmp(op, "clear")) {
		/* The serial shell serializes commands. Other channels keep draining. */
		memset(storage[i], 0, CAPACITY);
	}
	if (rc) {
		shell_print(sh, "capture:error %d", rc);
	} else if (*reply) {
		shell_print(sh, "capture:data %s", reply);
	} else {
		shell_print(sh, "capture:%s id=%u bytes=%u matched=%u wrapped=%u lost=%u gap=%u",
			    active    ? "armed"
			    : present ? "frozen"
				      : "empty",
			    generation, (unsigned int)used, matched, wrapped, lost, gap);
	}
	return rc;
}
SHELL_CMD_ARG_REGISTER(capture, NULL, "UART start [hex] | stop | status | clear | read ID OFFSET",
		       control, 3, 2);
