#include <string.h>
#include <zephyr/app_version.h>
#include <zephyr/kernel.h>
#include <zephyr/shell/shell.h>
#include "fixture.h"
#include "indicator.h"
#include "probe.h"

static K_MUTEX_DEFINE(diagnostics);
static K_SEM_DEFINE(wakeup, 0, 1);
static const struct shell *terminal;
static const char *const modes[] = {"live", "internal", "external"};

#ifdef CONFIG_PROBE_GUARDED
#define IMAGE_TYPE "guarded"
#else
#define IMAGE_TYPE "normal"
#endif

/* Keep the exact same identifier in the image and on the USB console. */
#if LINK_COUNT == 3
static const char descriptor[] = "TZNPROBE-ESP/1|esp32s3_devkitc/esp32s3/procpu|" IMAGE_TYPE
				 "|" APP_VERSION_STRING "|" PROBE_REVISION "|2|END";
#else
static const char descriptor[] = "TZNPROBE-UF2/1|rpi_pico/rp2040/w|" IMAGE_TYPE
				 "|" APP_VERSION_STRING "|" PROBE_REVISION "|1|END";
#endif

static int firmware(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	ARG_UNUSED(argv);
	shell_print(sh, "%s", descriptor);
	return 0;
}
SHELL_CMD_ARG_REGISTER(firmware, NULL, "Show firmware identity", firmware, 1, 0);

static int status(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	ARG_UNUSED(argv);
	shell_print(sh, "tznprobe %s rev=%s image=%s pair=%u control=2 channels=%u",
		    APP_VERSION_STRING, PROBE_REVISION, IMAGE_TYPE, PROFILE_VERSION + 1,
		    LINK_COUNT);
#if LINK_COUNT == 3
	shell_print(sh, "capture=1");
	shell_print(sh, "recording_mask=%u", bridge_recording());
#endif
	shell_print(sh, "watchdog_recovered=%d", probe_recovered());
	unsigned int key = irq_lock();
	bool busy = fixture_busy();
	irq_unlock(key);
	shell_print(sh, "fixture_busy=%d", busy);
	shell_print(sh, "usb=%s uptime_ms=%u mode=%s",
		    probe_configured() ? "configured" : "offline", k_uptime_get_32(),
		    modes[bridge_snapshot(0, false).mode]);
	struct indicator_status led = indicator_snapshot();
	shell_print(sh, "led=%s pulses=%u errors=%u rc=%d",
		    led.result ? "unknown" : (led.on ? "on" : "off"), led.pulses, led.errors,
		    led.result);
	for (unsigned int i = 0; i < LINK_COUNT; i++) {
		struct snapshot s = bridge_snapshot(i, false);
		shell_print(sh, "UART%u dtr=%u active=%u baud=%u format=%u%c%u", i, s.dtr, s.active,
			    s.line.baudrate, 5 + s.line.data_bits, "NOE"[s.line.parity],
			    s.line.stop_bits == UART_CFG_STOP_BITS_2 ? 2 : 1);
	}
	return 0;
}
SHELL_CMD_ARG_REGISTER(status, NULL, "Show version, USB, LED and UART state", status, 1, 0);

static int stats(const struct shell *sh, size_t argc, char **argv)
{
	bool reset = argc == 2;
	if (reset && strcmp(argv[1], "reset")) {
		return -EINVAL;
	}
	for (unsigned int i = 0; i < LINK_COUNT; i++) {
		struct counters c = bridge_snapshot(i, reset).stats;
		shell_print(sh,
			    "UART%u tx=%u rx=%u overflow=%u framing=%u errors=%u rejected=%u "
			    "sessions=%u discarded=%u",
			    i, c.tx, c.rx, c.overflow, c.framing, c.errors, c.rejected, c.sessions,
			    c.discarded);
	}
	if (reset) {
		shell_print(sh, "Counters reset");
	}
	return 0;
}
SHELL_CMD_ARG_REGISTER(stats, NULL, "Show counters or reset with 'stats reset'", stats, 1, 1);

static void worker(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	k_timeout_t delay = K_FOREVER;
	while (true) {
		k_sem_take(&wakeup, delay);
		k_mutex_lock(&diagnostics, K_FOREVER);
		if (bridge_snapshot(0, false).mode != EXTERNAL) {
			delay = K_FOREVER;
			k_mutex_unlock(&diagnostics);
			continue;
		}
		int result[LINK_COUNT];
		for (unsigned int i = 0; i < LINK_COUNT; i++) {
			result[i] = bridge_exchange(i);
		}
		const struct shell *sh = terminal;
		k_mutex_unlock(&diagnostics);
		for (unsigned int i = 0; i < LINK_COUNT; i++) {
			if (result[i]) {
				shell_error(sh, "UART%u: ERROR (ret=%d)", i, result[i]);
			} else {
				shell_print(sh, "UART%u: UART Debug Probe Loopback", i);
			}
		}
		delay = K_SECONDS(5);
	}
}
K_THREAD_DEFINE(loopback_worker, 2048, worker, NULL, NULL, NULL, 7, 0, 0);

static int select_mode(const struct shell *sh, size_t argc, char **argv)
{
	bool internal = !strcmp(argv[0], "selftest");
	bool on = argc == 1 || !strcmp(argv[1], "on");
	if (!on && strcmp(argv[1], "off")) {
		shell_error(sh, "Expected on or off");
		return -EINVAL;
	}
	if (k_mutex_lock(&diagnostics, K_MSEC(750))) {
		return -EBUSY;
	}
	enum probe_mode requested = internal ? INTERNAL : EXTERNAL;
	enum probe_mode current = bridge_snapshot(0, false).mode;
	int rc = 0;
	if (current != LIVE && current != requested) {
		rc = -EBUSY;
	} else {
		rc = bridge_mode(on ? requested : LIVE);
		if (rc && on) {
			(void)bridge_mode(LIVE);
		} else if (!internal && on && current == LIVE) {
			terminal = sh;
			k_sem_give(&wakeup);
		}
	}
	k_mutex_unlock(&diagnostics);
	if (rc) {
		shell_error(sh, "Mode change failed (%d)", rc);
	} else {
		shell_print(sh, "%s %s", argv[0], on ? "enabled" : "disabled");
	}
	return rc;
}
SHELL_CMD_ARG_REGISTER(loopback, NULL, "on/off: external jumper test every 5 seconds", select_mode,
		       2, 0);
SHELL_CMD_ARG_REGISTER(selftest, NULL, "[on]/off: internal UART loopback for host testing",
		       select_mode, 1, 1);

static int restart(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	/* Reserve the links until ROM entry, including against new Wi-Fi owners. */
	if (!bridge_storage_begin()) {
		shell_error(sh, "busy: close UART sessions, diagnostics and fixtures first");
		return -EBUSY;
	}
	probe_restart(!strcmp(argv[0], "bootsel"));
	return 0;
}
SHELL_CMD_ARG_REGISTER(bootsel, NULL, "Enter controller ROM bootloader", restart, 1, 0);
SHELL_CMD_ARG_REGISTER(reboot, NULL, "Restart firmware", restart, 1, 0);
