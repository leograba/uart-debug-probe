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
	int rc = memcmp(in, "TP2", 3) || in[5] || r.op > BREAK_LEASE
			 ? -EINVAL
			 : fixture_run(&r, wireless, &state);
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

static int control_cmd(const struct shell *sh, size_t argc, char **argv)
{
	ARG_UNUSED(argc);
	uint8_t in[CONTROL_REQUEST], out[CONTROL_REPLY];
	char text[CONTROL_REPLY * 2 + 1];
	if (strlen(argv[1]) != sizeof(in) * 2 ||
	    hex2bin(argv[1], sizeof(in) * 2, in, sizeof(in)) != sizeof(in)) {
		return -EINVAL;
	}
	control_frame(in, false, out);
	bin2hex(out, sizeof(out), text, sizeof(text));
	shell_print(sh, "control reply=%s", text);
	return 0;
}
SHELL_CMD_ARG_REGISTER(control, NULL, "TP2 target operation (hex)", control_cmd, 2, 0);
