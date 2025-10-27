#ifndef UART_DEBUG_PROBE_HELLO_MESSAGE_H_
#define UART_DEBUG_PROBE_HELLO_MESSAGE_H_

#ifdef __cplusplus
extern "C" {
#endif

/**
 * @brief Return the startup banner printed on the console.
 *
 * The value is a pointer to a static, null-terminated string that remains valid
 * for the lifetime of the application.
 */
const char *udp_hello_message(void);

#ifdef __cplusplus
}
#endif

#endif /* UART_DEBUG_PROBE_HELLO_MESSAGE_H_ */
