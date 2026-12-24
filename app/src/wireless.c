#include <string.h>
#include <zephyr/kernel.h>
#include <zephyr/net/net_if.h>
#include <zephyr/net/dhcpv4.h>
#include <zephyr/net/hostname.h>
#include <zephyr/net/wifi_mgmt.h>
#include <zephyr/shell/shell.h>
#include "probe.h"
#include "indicator.h"
#include "server.h"
#include "radio_health.h"

#include <zephyr/sys/reboot.h>
#ifndef CONFIG_SOC_ESP32S3_PROCPU
#include <whd_wifi_api.h>
#include <hardware/structs/watchdog.h>
#else
#include <esp_wifi.h>
static atomic_t modem_awake;
#endif

/* Only this worker touches sockets and credentials. The USB shell stays
 * independent even while AIROC joins an unavailable network. */
enum state {
	STARTING,
	UNPAIRED,
	DISABLED,
	JOINING,
	DHCP,
	ONLINE,
	RETRY,
	FAULT
};
static const char *const names[] = {"starting", "unpaired", "disabled", "joining",
				    "dhcp",     "online",   "retry",    "fault"};
static struct profile station;
static atomic_t enabled = ATOMIC_INIT(1), reconnect, erased;
static enum state state;
static atomic_t show_led;

static void update_indicator(void)
{
	unsigned int key = irq_lock();
	enum radio_light light = RADIO_DARK;
	if (atomic_get(&show_led)) {
		if (state == ONLINE) {
			bool busy = false;
			for (int i = 0; i < LINK_COUNT; i++) {
				busy |= bridge_owned(i, false) || bridge_owned(i, true);
			}
			light = busy ? RADIO_BUSY : RADIO_IDLE;
		} else if (state == DHCP || state == JOINING) {
			light = RADIO_JOIN;
		} else if (state == RETRY) {
			light = RADIO_RETRY;
		}
	}
	indicator_network(light);
	irq_unlock(key);
}
static atomic_t radio_failures;
static int last_error;
static struct net_in_addr ip;

static void publish(enum state next, int error, const struct net_in_addr *addr)
{
	unsigned int key = irq_lock();
	state = next;
	update_indicator();
	last_error = error;
	ip = addr ? *addr : (struct net_in_addr){0};
	irq_unlock(key);
}

static int join(struct net_if *iface)
{
	struct wifi_connect_req_params config = {
		.ssid = station.ssid,
		.ssid_length = station.ssid_len,
		.psk = station.pass,
		.psk_length = station.pass_len,
		.security = WIFI_SECURITY_TYPE_PSK,
		.channel = WIFI_CHANNEL_ANY,
		.band = WIFI_FREQ_BAND_2_4_GHZ,
	};
	return net_mgmt(NET_REQUEST_WIFI_CONNECT, iface, &config, sizeof(config));
}

static bool running(void)
{
	return atomic_get(&enabled) && !atomic_get(&reconnect);
}

static int serve(struct net_if *iface)
{
	BUILD_ASSERT(IS_ENABLED(CONFIG_WIFI_STA_AUTO_DHCPV4));
	publish(DHCP, 0, NULL);
	int64_t deadline = k_uptime_get() + 30000;
	while (running() && !net_if_is_dormant(iface)) {
		struct net_in_addr *addr = net_if_ipv4_get_global_addr(iface, NET_ADDR_PREFERRED);
		if (addr && addr->s_addr) {
			int rc = server_open();
			if (rc) {
				return rc;
			}
#ifdef CONFIG_SOC_ESP32S3_PROCPU
			wifi_ps_type_t ps;

			atomic_set(&modem_awake,
				   esp_wifi_get_ps(&ps) == ESP_OK && ps == WIFI_PS_NONE);
#endif
			publish(ONLINE, 0, addr);
			while (running() && !net_if_is_dormant(iface)) {
				addr = net_if_ipv4_get_global_addr(iface, NET_ADDR_PREFERRED);
				if (!addr || addr->s_addr != ip.s_addr) {
					break;
				}
				server_step();
				if (atomic_get(&show_led)) {
					update_indicator();
				}
				k_sleep(K_MSEC(2));
			}
			server_close();
			break;
		}
		if (k_uptime_get() > deadline) {
			return -ETIMEDOUT;
		}
		k_sleep(K_MSEC(100));
	}
	return -ENETDOWN;
}

static void network(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	int rc;
	struct net_if *iface = net_if_get_wifi_sta();
	if (!iface || server_credentials(&station)) {
		publish(FAULT, -ENODEV, NULL);
		return;
	}
	while (true) {
		while (!atomic_get(&enabled)) {
			if (atomic_get(&erased)) {
				publish(UNPAIRED, 0, NULL);
				return;
			}
			publish(DISABLED, 0, NULL);
			k_sleep(K_MSEC(100));
		}
		atomic_clear(&reconnect);
		publish(JOINING, 0, NULL);
		rc = join(iface);
		if (!rc || rc == -EALREADY) {
			/* ESP reports request acceptance before association. Do not
			 * tear the connection down while the interface is dormant. */
			int64_t deadline = k_uptime_get() + 20000;
			while (running() && net_if_is_dormant(iface) && k_uptime_get() < deadline) {
				k_sleep(K_MSEC(100));
			}
			rc = net_if_is_dormant(iface) ? -ETIMEDOUT : serve(iface);
			net_dhcpv4_stop(iface);
			net_mgmt(NET_REQUEST_WIFI_DISCONNECT, iface, NULL, 0);
		}
		publish(RETRY, rc, NULL);
		for (int i = 0; i < 100 && running(); i++) {
			k_sleep(K_MSEC(100));
		}
	}
}
K_THREAD_DEFINE(wifi_worker, 7168, network, NULL, NULL, NULL, 6, 0, SYS_FOREVER_MS);

#ifndef CONFIG_SOC_ESP32S3_PROCPU
/* Association can stay up indefinitely after the controller stops
 * responding. This command reads the chip itself without sending a packet
 * or logging the address. Run on a separate thread because WHD may block.
 */
#define RECOVERY_USED 0x57505242u
extern whd_interface_t airoc_wifi_get_whd_interface(void);

static void check_radio(void *a, void *b, void *c)
{
	ARG_UNUSED(a);
	ARG_UNUSED(b);
	ARG_UNUSED(c);
	struct radio_health health = {
		.recovery_used = watchdog_hw->scratch[2] == RECOVERY_USED,
	};
	while (true) {
		k_sleep(K_SECONDS(15));
		if (!atomic_get(&enabled) || atomic_get(&erased)) {
			health.failures = health.successes = 0;
			atomic_clear(&radio_failures);
			continue;
		}
		whd_interface_t interface = airoc_wifi_get_whd_interface();
		whd_mac_t mac;
		bool ok = interface && whd_wifi_get_mac_address(interface, &mac) == WHD_SUCCESS;
		bool standalone = !IS_ENABLED(CONFIG_PROBE_GUARDED) && !probe_usb_seen();
		bool restart = radio_sample(&health, ok, standalone);
		atomic_set(&radio_failures, health.failures);

		/* Reserve scratch 2 across warm resets. Never restart repeatedly
		 * on a failed controller, or interrupt an enumerated USB host. */
		if (!health.recovery_used && watchdog_hw->scratch[2] == RECOVERY_USED) {
			watchdog_hw->scratch[2] = 0;
		}
		if (restart && !probe_usb_seen() && atomic_get(&enabled) &&
		    bridge_storage_begin()) {
			watchdog_hw->scratch[2] = RECOVERY_USED;
			probe_restart(false);
		}
	}
}
K_THREAD_DEFINE(health_worker, 3072, check_radio, NULL, NULL, NULL, 9, 0, SYS_FOREVER_MS);

#endif

void wireless_start(void)
{
	radio_wake_start();
	/* Finish flash writes before a host can start forwarding. */
	int rc = pairing_load(&station);
	if (rc == -ENOENT) {
		publish(UNPAIRED, 0, NULL);
	} else if (rc) {
		publish(FAULT, rc, NULL);
	} else {
		k_thread_start(wifi_worker);
#ifndef CONFIG_SOC_ESP32S3_PROCPU
		k_thread_start(health_worker);
#endif
	}
}

static int wifi_cmd(const struct shell *sh, size_t argc, char **argv)
{
	const char *cmd = argc == 1 ? "status" : argv[1];
	unsigned int key = irq_lock();
	enum state now = state;
	struct net_in_addr addr = ip;
	int error = last_error;
	irq_unlock(key);
	if (!strcmp(cmd, "led-on") || !strcmp(cmd, "led-off")) {
		atomic_set(&show_led, !strcmp(cmd, "led-on"));
		update_indicator();
		shell_print(sh, "Wi-Fi LED %s", atomic_get(&show_led) ? "on" : "off");
		return 0;
	}
	if (!strcmp(cmd, "status")) {
		char text[NET_IPV4_ADDR_LEN];
		unsigned int failed = atomic_get(&radio_failures);
		bool stalled = failed >= FAILED_CHECKS && atomic_get(&enabled);
		shell_print(sh, "wifi=%s ip=%s host=%s.local rc=%d wakes=%u radio_failures=%u",
			    stalled ? "stalled" : names[now],
			    net_addr_ntop(NET_AF_INET, &addr, text, sizeof(text)),
			    net_hostname_get(), stalled ? -EIO : error, radio_notifications(),
			    failed);
#ifdef CONFIG_SOC_ESP32S3_PROCPU
		if (now == ONLINE) {
			shell_print(sh, "modem_awake_at_join=%d", (int)atomic_get(&modem_awake));
		}
#endif
		return 0;
	}
	if (!strcmp(cmd, "forget")) {
		if (now != DISABLED && now != UNPAIRED && now != FAULT) {
			shell_error(sh, "Run wifi disable and wait for wifi=disabled");
			return -EBUSY;
		}
		int rc = pairing_forget();
		if (!rc) {
			atomic_set(&erased, 1);
			publish(UNPAIRED, 0, NULL);
			shell_print(sh, "Pairing erased. Reboot to clear RAM");
		}
		return rc;
	}
	if (atomic_get(&erased) || now == STARTING || now == UNPAIRED || now == FAULT) {
		shell_error(sh, "Provision and reboot first");
		return -ENODEV;
	}
	if (!strcmp(cmd, "disable")) {
		atomic_clear(&enabled);
	} else if (!strcmp(cmd, "enable")) {
		atomic_set(&enabled, 1);
	} else if (!strcmp(cmd, "reconnect")) {
		atomic_set(&reconnect, 1);
		atomic_set(&enabled, 1);
	} else {
		return -EINVAL;
	}
	shell_print(sh, "wifi %s requested", cmd);
	return 0;
}
SHELL_CMD_ARG_REGISTER(wifi, NULL,
		       "status | enable | disable | reconnect | forget | led-on | led-off",
		       wifi_cmd, 1, 1);

static int sessions(const struct shell *sh, size_t argc, char **argv)
{
	if (argc > 1) {
		if (argc != 3 || strcmp(argv[1], "close") ||
		    (strlen(argv[2]) != 1 || (unsigned int)(argv[2][0] - '0') >= LINK_COUNT)) {
			return -EINVAL;
		}
		unsigned int index = argv[2][0] - '0';
		bridge_release(index, true);
		bridge_release(index, false);
	}
	for (unsigned int i = 0; i < LINK_COUNT; i++) {
		struct snapshot s = bridge_snapshot(i, false);
		const char *owner = s.mode == EXTERNAL ? "loopback"
				    : s.remote         ? "wifi"
				    : s.active         ? "usb"
						       : "none";
		shell_print(sh, "UART%u owner=%s monitor=%u drops=%u baud=%u", i, owner,
			    s.observing, s.observer_drops, s.line.baudrate);
	}
	return 0;
}
SHELL_CMD_ARG_REGISTER(sessions, NULL, "List owners or close remote sessions with close <channel>",
		       sessions, 1, 2);
