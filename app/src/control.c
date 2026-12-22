#include <zephyr/kernel.h>
#include <zephyr/sys/byteorder.h>
#include <zephyr/shell/shell.h>
#include "control.h"
#include "fixture.h"

/* Same fixed-length request on USB (hex) and TLS (binary). The caller
 * assembles a complete frame before dispatch. Never echo the lease token. */
void control_frame(const uint8_t *in, bool wireless, uint8_t *out)
{
	struct report state = {0};
	struct request r = {
		.channel = in[3],
		.op = in[4],
		.revision = sys_get_le32(in + 6),
		.id = sys_get_le64(in + 10),
		.timing = {sys_get_le16(in + 34), sys_get_le16(in + 36), sys_get_le16(in + 38)},
	};
	memcpy(r.owner, in + 18, sizeof(r.owner));
	int rc = -EINVAL;
	if (!memcmp(in, "TP2", 3) && in[5] <= 15 && r.op <= BREAK_LEASE) {
		unsigned key = irq_lock();
		rc = 0;
		if (r.op >= ON && r.op < CANCEL) {
			struct request check = {.channel = r.channel};
			rc = fixture_run(&check, wireless, &state);
			if (!rc && r.id <= state.last) {
				rc = -EALREADY;
			}
			if (!rc &&
			    (sys_get_le64(in + 40) != state.last || in[5] != state.applied)) {
				rc = -ESTALE;
			}
		}
		if (!rc) {
			rc = fixture_run(&r, wireless, &state);
		}
		irq_unlock(key);
	}
	memcpy(out + 36, in + 48, 8);
	memcpy(out, "TP2", 3);
	out[3] = -rc;
	sys_put_le32(state.config.revision, out + 4);
	sys_put_le64(state.id, out + 8);
	sys_put_le32(state.remaining_ms, out + 16);
	out[20] = state.config.supply;
	out[21] = state.config.strap;
	out[22] = state.config.wireless;
	out[23] = state.config.buttons;
	out[24] = state.outcome;
	out[25] = state.applied;
	out[26] = state.leased;
	out[27] = r.channel;
	sys_put_le64(state.last, out + 28);
}

/* Consume the token outside line editing, history and echo. */
static char frame[2 * CONTROL_REQUEST];
static size_t used;
static void receive_control(const struct shell *sh, uint8_t *data, size_t len, void *ctx)
{
	ARG_UNUSED(ctx);
	for (size_t i = 0; i < len; i++) {
		if (data[i] != '\r' && data[i] != '\n') {
			if (used < sizeof(frame)) {
				frame[used++] = data[i];
			} else {
				used = sizeof(frame) + 1;
			}
			continue;
		}
		uint8_t in[CONTROL_REQUEST], out[CONTROL_REPLY];
		char text[CONTROL_REPLY * 2 + 1];
		bool valid = used == sizeof(frame) &&
			     hex2bin(frame, sizeof(frame), in, sizeof(in)) == sizeof(in);
		memset(frame, 0, sizeof(frame));
		used = 0;
		shell_set_bypass(sh, NULL, NULL);
		if (!valid) {
			shell_error(sh, "control frame rejected");
			return;
		}
		control_frame(in, false, out);
		bin2hex(out, sizeof(out), text, sizeof(text));
		shell_print(sh, "control reply=%s", text);
		return;
	}
}

static int control_cmd(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	ARG_UNUSED(argv);
	used = 0;
	shell_set_bypass(sh, receive_control, NULL);
	shell_print(sh, "control ready v2");
	return 0;
}
SHELL_CMD_ARG_REGISTER(control, NULL, "TP2 target operation (Enter cancels)", control_cmd, 1, 0);
