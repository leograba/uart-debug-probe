#include <zephyr/drivers/entropy.h>
#include <zephyr/kvss/nvs.h>
#include <zephyr/shell/shell.h>
#include <zephyr/storage/flash_map.h>
#include <zephyr/sys/crc.h>
#include <zephyr/sys/byteorder.h>
#include <mbedtls/platform_util.h>
#include <mbedtls/private/hmac_drbg.h>
#include "pairing.h"
#include "probe.h"

BUILD_ASSERT(sizeof(struct profile) == 274);
BUILD_ASSERT(!IS_ENABLED(CONFIG_TEST_RANDOM_GENERATOR));
BUILD_ASSERT(!IS_ENABLED(CONFIG_MBEDTLS_PSA_CRYPTO_EXTERNAL_RNG_ALLOW_NON_CSPRNG));

static struct nvs_fs store = {
	.flash_device = PARTITION_DEVICE(storage_partition),
	.offset = PARTITION_OFFSET(storage_partition),
	.sector_size = 4096,
	.sector_count = PARTITION_SIZE(storage_partition) / 4096,
};
static mbedtls_hmac_drbg_context rng;
static atomic_t seeded;
static K_MUTEX_DEFINE(random_lock);

static int random_bytes(const struct device *dev, uint8_t *data, uint16_t len)
{
	ARG_UNUSED(dev);
	if (!atomic_get(&seeded) || k_is_in_isr()) {
		return -EAGAIN;
	}
	if (k_mutex_lock(&random_lock, K_MSEC(100))) {
		return -EBUSY;
	}
	int result = mbedtls_hmac_drbg_random(&rng, data, len);
	k_mutex_unlock(&random_lock);
	return result ? -EIO : 0;
}
static DEVICE_API(entropy, paired_rng) = {.get_entropy = random_bytes};
DEVICE_DT_DEFINE(DT_NODELABEL(probe_rng), NULL, NULL, NULL, NULL, PRE_KERNEL_1,
		 CONFIG_ENTROPY_INIT_PRIORITY, &paired_rng);

static bool valid(const struct profile *p)
{
	const uint8_t zero[sizeof(p->seed)] = {0};
	if (!memcmp(p->seed, zero, sizeof(p->seed))) {
		return false;
	}
	for (int i = 0; i < ENDPOINTS; i++) {
		if (!memcmp(p->keys[i], zero, KEY_BYTES)) {
			return false;
		}
		for (int j = 0; j < i; j++) {
			if (!memcmp(p->keys[i], p->keys[j], KEY_BYTES)) {
				return false;
			}
		}
	}
	return p->version == 1 && p->ssid_len && p->ssid_len <= sizeof(p->ssid) &&
	       p->pass_len >= 8 && p->pass_len <= sizeof(p->pass);
}

static int save(const struct profile *p)
{
	if (!store.ready || !valid(p)) {
		return -EINVAL;
	}
	return nvs_write(&store, 1, p, sizeof(*p)) == sizeof(*p) ? 0 : -EIO;
}

/* Record 1 stays readable by earlier firmware. Record 2 grants control
 * only alongside the UART credentials from the same provisioning. */
struct control_record {
	uint8_t binding[32];
	uint8_t key[KEY_BYTES];
};
static struct control_record control;
static bool has_control;

const uint8_t *pairing_control_key(void)
{
	return has_control ? control.key : NULL;
}

static bool separate(const struct profile *p, const uint8_t *key)
{
	if (!memcmp(key, (uint8_t[KEY_BYTES]){0}, KEY_BYTES)) {
		return false;
	}
	for (int i = 0; i < ENDPOINTS; i++) {
		if (!memcmp(key, p->keys[i], KEY_BYTES)) {
			return false;
		}
	}
	return true;
}

static int bind_keys(const struct profile *p, uint8_t *binding)
{
	const mbedtls_md_info_t *md = mbedtls_md_info_from_type(MBEDTLS_MD_SHA256);
	return md ? mbedtls_md(md, p->keys[0], sizeof(p->keys), binding) : -EIO;
}

static int provision(const struct profile *p, const uint8_t *key)
{
	if (!store.ready || !valid(p)) {
		return -EINVAL;
	}
	if (!key) {
		int rc = nvs_delete(&store, 2);
		return rc && rc != -ENOENT ? rc : save(p);
	}
	struct control_record next;
	if (!separate(p, key) || bind_keys(p, next.binding)) {
		return -EINVAL;
	}
	memcpy(next.key, key, KEY_BYTES);
	int n = nvs_write(&store, 2, &next, sizeof(next));
	mbedtls_platform_zeroize(&next, sizeof(next));
	return n == sizeof(next) ? save(p) : -EIO;
}

int pairing_load(struct profile *p)
{
	int rc = nvs_mount(&store);
	if (rc) {
		return rc;
	}
	int n = nvs_read(&store, 1, p, sizeof(*p));
	if (n != sizeof(*p) || !valid(p)) {
		return n == -ENOENT ? -ENOENT : -EIO;
	}
	/* RP2040 lacks the RP2350 TRNG. Start from the host's independent OS
	 * seed. Commit next boot's seed before allowing any TLS operations.
	 */
	mbedtls_hmac_drbg_init(&rng);
	const mbedtls_md_info_t *md = mbedtls_md_info_from_type(MBEDTLS_MD_SHA256);
	if (!md || mbedtls_hmac_drbg_seed_buf(&rng, md, p->seed, sizeof(p->seed)) ||
	    mbedtls_hmac_drbg_random(&rng, p->seed, sizeof(p->seed)) || save(p)) {
		return -EIO;
	}
	mbedtls_platform_zeroize(p->seed, sizeof(p->seed));
	uint8_t binding[32];
	has_control = nvs_read(&store, 2, &control, sizeof(control)) == sizeof(control) &&
		      separate(p, control.key) && !bind_keys(p, binding) &&
		      !memcmp(binding, control.binding, sizeof(binding));
	if (!has_control) {
		mbedtls_platform_zeroize(&control, sizeof(control));
	}
	atomic_set(&seeded, 1);
	return 0;
}

int pairing_forget(void)
{
	if (!bridge_storage_begin()) {
		return -EBUSY;
	}
	int rc = store.ready ? nvs_clear(&store) : -EIO;
	bridge_storage_end();
	return rc;
}

/* The secret payload never goes through shell parsing, echo or history.
 * A single line of hex plus CRC32 permits paced writes over CDC ACM.
 */
static char input[(sizeof(struct profile) + KEY_BYTES + 4) * 2];
static size_t used, payload;

static void receive_profile(const struct shell *sh, uint8_t *data, size_t len, void *ctx)
{
	ARG_UNUSED(ctx);
	for (size_t i = 0; i < len; i++) {
		if (data[i] != '\r' && data[i] != '\n') {
			if (used < sizeof(input)) {
				input[used++] = data[i];
			} else {
				used = sizeof(input) + 1;
			}
			continue;
		}
		static uint8_t raw[sizeof(input) / 2];
		int rc = -EINVAL;
		if (used == (payload + 4) * 2 &&
		    hex2bin(input, used, raw, sizeof(raw)) == payload + 4 &&
		    crc32_ieee(raw, payload) == sys_get_le32(raw + payload)) {
			if (bridge_storage_begin()) {
				rc = provision((const struct profile *)raw,
					       payload > sizeof(struct profile)
						       ? raw + sizeof(struct profile)
						       : NULL);
				bridge_storage_end();
			} else {
				rc = -EBUSY;
			}
		}
		mbedtls_platform_zeroize(raw, sizeof(raw));
		mbedtls_platform_zeroize(input, sizeof(input));
		used = 0;
		shell_set_bypass(sh, NULL, NULL);
		shell_print(sh, "pair result=%d (reboot to apply)", rc);
		return;
	}
}

static int pair(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	bool extended = !strcmp(argv[0], "pair2");
	payload = sizeof(struct profile) + (extended ? KEY_BYTES : 0);
	if (!store.ready) {
		return -EIO;
	}
	used = 0;
	shell_set_bypass(sh, receive_profile, NULL);
	shell_print(sh, "pair ready v%d", extended ? 2 : 1);
	return 0;
}
SHELL_CMD_ARG_REGISTER(pair, NULL, "USB provisioning via ./probe pair (Enter cancels)", pair, 1, 0);
SHELL_CMD_ARG_REGISTER(pair2, NULL, "USB provisioning with control key", pair, 1, 0);
