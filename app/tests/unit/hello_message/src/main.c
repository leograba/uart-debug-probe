#include <string.h>
#include <zephyr/ztest.h>
#include <uart_debug_probe/hello_message.h>

ZTEST(hello_message, test_returns_expected_string)
{
	const char *message = udp_hello_message();

	zassert_not_null(message, "message should not be NULL");
	zassert_equal(strcmp(message, "UART Debug Probe: hello world"), 0,
		      "unexpected hello message");
}

ZTEST_SUITE(hello_message, NULL, NULL, NULL, NULL, NULL);
