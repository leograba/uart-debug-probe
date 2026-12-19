/* Native test adapter. Send this process's stdin and stdout over a socketpair
 * or loopback TCP to exercise the production codec against unmodified pySerial.
 */
#include <stdio.h>
#include <stdint.h>
#include "rfc2217.h"

static uint32_t line[5] = {0, 115200, 8, 1, 1};

static uint32_t configure(unsigned int port, uint8_t command, uint32_t value)
{
	(void)port;
	if (command == PURGE) {
		return value;
	}
	if (value) {
		line[command] = value;
	}
	return line[command];
}

int main(void)
{
	struct rfc2217 r = {0};
	int ch;
	while ((ch = getchar()) != EOF) {
		int rc = rfc_feed(&r, ch, 0, configure);
		if (rc < 0) {
			return 1;
		}
		if (rc > 0) {
			uint8_t out[2], byte = ch;
			fwrite(out, 1, rfc_escape(out, &byte, 1), stdout);
		} else {
			fwrite(r.reply, 1, r.length, stdout);
		}
		fflush(stdout);
	}
	return 0;
}
