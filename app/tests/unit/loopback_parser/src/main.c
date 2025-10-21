#include <zephyr/ztest.h>

#include <uart_debug_probe/loopback_cmd_parser.h>

static enum loopback_cmd feed_string(struct loopback_cmd_parser *parser, const char *text)
{
	enum loopback_cmd last = LOOPBACK_CMD_NONE;

	for (const char *ch = text; *ch != '\0'; ++ch) {
		last = loopback_cmd_parser_feed(parser, *ch);
	}

	return last;
}

ZTEST(loopback_parser, test_enable_command_detected)
{
	struct loopback_cmd_parser parser;

	loopback_cmd_parser_init(&parser);
	enum loopback_cmd result = feed_string(&parser, "loopback on\n");

	zassert_equal(result, LOOPBACK_CMD_ENABLE, "loopback on should enable mode");
}

ZTEST(loopback_parser, test_disable_command_detected)
{
	struct loopback_cmd_parser parser;

	loopback_cmd_parser_init(&parser);

	feed_string(&parser, "loopback on\n");
	enum loopback_cmd result = feed_string(&parser, "loopback off\n");

	zassert_equal(result, LOOPBACK_CMD_DISABLE, "loopback off should disable mode");
}

ZTEST(loopback_parser, test_ignore_unrecognized_input)
{
	struct loopback_cmd_parser parser;

	loopback_cmd_parser_init(&parser);

	enum loopback_cmd result = feed_string(&parser, "status\n");

	zassert_equal(result, LOOPBACK_CMD_NONE, "unexpected input should be ignored");
}

ZTEST_SUITE(loopback_parser, NULL, NULL, NULL, NULL, NULL);
