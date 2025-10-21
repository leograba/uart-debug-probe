#include <ctype.h>
#include <string.h>

#include <uart_debug_probe/loopback_cmd_parser.h>

static void reset_parser(struct loopback_cmd_parser *parser)
{
	parser->length = 0U;
	memset(parser->buffer, 0, sizeof(parser->buffer));
}

void loopback_cmd_parser_init(struct loopback_cmd_parser *parser)
{
	if (parser == NULL) {
		return;
	}

	reset_parser(parser);
}

enum loopback_cmd loopback_cmd_parser_feed(struct loopback_cmd_parser *parser, char ch)
{
	if (parser == NULL) {
		return LOOPBACK_CMD_NONE;
	}

	if (ch == '\n' || ch == '\r') {
		enum loopback_cmd cmd = LOOPBACK_CMD_NONE;

		parser->buffer[parser->length] = '\0';

		char *start = parser->buffer;

		while (*start != '\0' && isspace((unsigned char)*start) != 0) {
			++start;
		}

		char *end = start + strlen(start);
		while (end > start && isspace((unsigned char)end[-1]) != 0) {
			--end;
		}
		*end = '\0';

		for (char *p = start; *p != '\0'; ++p) {
			*p = (char)tolower((unsigned char)*p);
		}

		if (strcmp(start, "loopback on") == 0) {
			cmd = LOOPBACK_CMD_ENABLE;
		} else if (strcmp(start, "loopback off") == 0) {
			cmd = LOOPBACK_CMD_DISABLE;
		}

		reset_parser(parser);
		return cmd;
	}

	if (!isprint((unsigned char)ch) && !isspace((unsigned char)ch)) {
		return LOOPBACK_CMD_NONE;
	}

	if (parser->length >= (sizeof(parser->buffer) - 1U)) {
		reset_parser(parser);
	}

	parser->buffer[parser->length++] = ch;

	return LOOPBACK_CMD_NONE;
}
