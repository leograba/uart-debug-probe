#ifndef UART_DEBUG_PROBE_LOOPBACK_CMD_PARSER_H_
#define UART_DEBUG_PROBE_LOOPBACK_CMD_PARSER_H_

#include <stddef.h>

enum loopback_cmd {
	LOOPBACK_CMD_NONE = 0,
	LOOPBACK_CMD_ENABLE,
	LOOPBACK_CMD_DISABLE,
};

struct loopback_cmd_parser {
	char buffer[32];
	size_t length;
};

void loopback_cmd_parser_init(struct loopback_cmd_parser *parser);
enum loopback_cmd loopback_cmd_parser_feed(struct loopback_cmd_parser *parser, char ch);

#endif /* UART_DEBUG_PROBE_LOOPBACK_CMD_PARSER_H_ */
