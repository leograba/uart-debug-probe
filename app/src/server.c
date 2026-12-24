#include <zephyr/kernel.h>
#include <zephyr/net/socket.h>
#include <zephyr/net/tls_credentials.h>
#include "probe.h"
#include "control.h"
#include "rfc2217.h"
#include "server.h"

struct client {
	int fd;
	bool claimed;
	struct rfc2217 rfc;
	int64_t deadline;
	size_t pos, end, sent, length;
	uint8_t input[256], output[512];
};

struct endpoint {
	int listener;
	struct client client;
};

/* A listener and client per role, plus one socket for rejecting a busy client. */
BUILD_ASSERT(CONFIG_TLS_MAX_CREDENTIALS_NUMBER >= 2 * (ENDPOINTS + 1));
BUILD_ASSERT(CONFIG_NET_SOCKETS_TLS_MAX_CONTEXTS >= 2 * (ENDPOINTS + 1) + 1);
static struct endpoint endpoints[ENDPOINTS + 1];
static int count;
static const uint8_t identity[] = "probe";

int server_credentials(const struct profile *p)
{
	const uint8_t *control = pairing_control_key();
	count = ENDPOINTS + (control != NULL);
	for (int i = 0; i < count; i++) {
		const uint8_t *key = i == ENDPOINTS ? control : p->keys[i];
		endpoints[i].listener = -1;
		endpoints[i].client.fd = -1;
		/* Independent per-port keys bind the authenticated stream to
		 * one UART and role even if a connection is redirected. */
		if (tls_credential_add(i + 1, TLS_CREDENTIAL_PSK, key, KEY_BYTES) ||
		    tls_credential_add(i + 1, TLS_CREDENTIAL_PSK_ID, identity,
				       sizeof(identity) - 1)) {
			return -EIO;
		}
	}
	return 0;
}

static void drop(int i)
{
	struct client *c = &endpoints[i].client;
	if (c->claimed) {
		bridge_release(i % LINK_COUNT, i >= LINK_COUNT);
	}
	if (c->fd >= 0) {
		zsock_close(c->fd);
	}
	*c = (struct client){.fd = -1};
}

void server_close(void)
{
	for (int i = 0; i < count; i++) {
		drop(i);
		if (endpoints[i].listener >= 0) {
			zsock_close(endpoints[i].listener);
			endpoints[i].listener = -1;
		}
	}
}

int server_open(void)
{
	for (int i = 0; i < count; i++) {
		struct net_sockaddr_in addr = {
			.sin_family = NET_AF_INET,
			.sin_port = net_htons(i == ENDPOINTS ? 4200
							     : (i < LINK_COUNT ? 4000 : 4100) +
								       i % LINK_COUNT),
		};
		int fd = zsock_socket(NET_AF_INET, NET_SOCK_STREAM, NET_IPPROTO_TLS_1_2);
		endpoints[i].listener = fd;
		sec_tag_t tag = i + 1;
		int defer = 0, yes = 1;
		if (fd < 0 ||
		    zsock_setsockopt(fd, ZSOCK_SOL_TLS, ZSOCK_TLS_SEC_TAG_LIST, &tag,
				     sizeof(tag)) ||
		    zsock_setsockopt(fd, ZSOCK_SOL_TLS, ZSOCK_TLS_HANDSHAKE_ON_ACCEPT, &defer,
				     sizeof(defer)) ||
		    zsock_setsockopt(fd, ZSOCK_SOL_SOCKET, ZSOCK_SO_REUSEADDR, &yes, sizeof(yes)) ||
		    zsock_fcntl(fd, ZVFS_F_SETFL, ZVFS_O_NONBLOCK) ||
		    zsock_bind(fd, (struct net_sockaddr *)&addr, sizeof(addr)) ||
		    zsock_listen(fd, 1)) {
			int rc = -errno;
			server_close();
			return rc;
		}
	}
	return 0;
}

static void accept_client(struct endpoint *ep)
{
	int fd = zsock_accept(ep->listener, NULL, NULL);
	if (fd < 0) {
		return;
	}
	int yes = 1;
	if (ep != &endpoints[ENDPOINTS] && ep->client.fd >= 0 && !ep->client.claimed) {
		drop(ep - endpoints);
	}
	if (ep->client.fd >= 0 || zsock_fcntl(fd, ZVFS_F_SETFL, ZVFS_O_NONBLOCK) ||
	    zsock_setsockopt(fd, ZSOCK_SOL_SOCKET, ZSOCK_SO_KEEPALIVE, &yes, sizeof(yes))) {
		zsock_close(fd);
		return;
	}
	ep->client.fd = fd;
	ep->client.deadline = k_uptime_get() + 4000;
}

static uint32_t query(unsigned int port, uint8_t cmd, uint32_t value)
{
	/* An observer only has a virtual line. Accept pySerial's open-time
	 * defaults without changing the writer. Queries report hardware. */
	if (value) {
		return value;
	}
	struct uart_config line = bridge_snapshot(port, false).line;
	switch (cmd) {
	case BAUD:
		return line.baudrate;
	case DATA_BITS:
		return line.data_bits + 5;
	case PARITY:
		return line.parity + 1;
	case STOP_BITS:
		return line.stop_bits == UART_CFG_STOP_BITS_2 ? 2 : 1;
	case PURGE:
		/* No shared UART buffers are touched by a monitor. */
		return value;
	default:
		return 0;
	}
}

static int consume(struct client *c, unsigned int port, bool observer)
{
	while (c->pos < c->end && sizeof(c->output) - c->length >= sizeof(c->rfc.reply)) {
		uint8_t byte = c->input[c->pos];
		/* Keep an unconsumed data byte on backpressure, including IAC IAC. */
		struct rfc2217 previous = c->rfc;
		int rc = rfc_feed(&c->rfc, byte, port, observer ? query : bridge_control);
		if (rc < 0 || (rc > 0 && observer)) {
			return -EPROTO;
		}
		if (rc > 0) {
			size_t end = c->pos + 1;
			while (end < c->end && c->input[end] != 255) {
				end++;
			}
			int n = bridge_write(port, c->input + c->pos, end - c->pos);
			if (n < 0) {
				return n;
			}
			if (n == 0) {
				c->rfc = previous;
				break;
			}
			c->pos += n;
		} else {
			memcpy(c->output + c->length, c->rfc.reply, c->rfc.length);
			c->length += c->rfc.length;
			c->pos++;
		}
	}
	return 0;
}

static int service(struct client *c, unsigned int port, bool observer)
{
	int64_t now = k_uptime_get();
	if ((!rfc_ready(&c->rfc) || c->length) && now >= c->deadline) {
		return -ETIMEDOUT;
	}
	if (c->claimed && !bridge_owned(port, observer)) {
		return -ECANCELED;
	}
	/* A nonblocking TLS send must retry the same buffer after EAGAIN. */
	if (!c->length) {
		if (c->pos == c->end) {
			int n = zsock_recv(c->fd, c->input, sizeof(c->input), ZSOCK_MSG_DONTWAIT);
			if (!n || (n < 0 && errno != EAGAIN)) {
				return -EIO;
			}
			if (n > 0) {
				if (!c->claimed) {
					if (bridge_acquire(port, observer)) {
						return -EBUSY;
					}
					c->claimed = true;
				}
				c->pos = 0;
				c->end = n;
			}
		}
		if (consume(c, port, observer)) {
			return -EPROTO;
		}
		if (!c->length && rfc_ready(&c->rfc) && !c->rfc.paused) {
			uint8_t bytes[sizeof(c->output) / 2];
			int n = bridge_read(port, observer, bytes, sizeof(bytes));
			if (n < 0) {
				return n;
			}
			c->length = rfc_escape(c->output, bytes, n);
		}
		if (c->length && rfc_ready(&c->rfc)) {
			c->deadline = now + 10000;
		}
	}
	if (c->length) {
		int n = zsock_send(c->fd, c->output + c->sent, c->length - c->sent,
				   ZSOCK_MSG_DONTWAIT);
		if (n < 0 && errno == EAGAIN) {
			return 0;
		}
		if (n <= 0) {
			return -EIO;
		}
		c->sent += n;
		if (c->sent == c->length) {
			c->sent = c->length = 0;
		}
	}
	return 0;
}

/* One TP1 or TP2 request per authenticated connection. Never take a UART
 * lease. No retries of the physical operation on partial sends. */
static int control_step(struct client *c)
{
	if (k_uptime_get() >= c->deadline) {
		return -ETIMEDOUT;
	}
	if (!c->length) {
		int n = zsock_recv(c->fd, c->input + c->end, sizeof(c->input) - c->end,
				   ZSOCK_MSG_DONTWAIT);
		if (n <= 0) {
			return n < 0 && errno == EAGAIN ? 0 : -EIO;
		}
		c->end += n;
		if (c->end < 4) {
			return 0;
		}
		if (!memcmp(c->input, "TP2", 3)) {
			if (c->end < CONTROL_REQUEST) {
				return 0;
			}
			if (c->end != CONTROL_REQUEST) {
				return -EPROTO;
			}
			control_frame(c->input, true, c->output);
			c->length = CONTROL_REPLY;
		} else {
			if (c->end != 4 || memcmp(c->input, "TP1", 3) ||
			    c->input[3] >= 2 * LINK_COUNT) {
				return -EPROTO;
			}
			unsigned key = irq_lock();
			c->output[0] = !pairing_control_key() || pulse_start(c->input[3]) ? 1 : 0;
			irq_unlock(key);
			c->length = 1;
		}
	}
	int n = zsock_send(c->fd, c->output + c->pos, c->length - c->pos, ZSOCK_MSG_DONTWAIT);
	if (n < 0 && errno == EAGAIN) {
		return 0;
	}
	if (n <= 0) {
		return -EIO;
	}
	c->pos += n;
	return c->pos == c->length ? -ECONNRESET : 0;
}

void server_step(void)
{
	for (int i = 0; i < count; i++) {
		struct endpoint *ep = &endpoints[i];
		accept_client(ep);
		if (ep->client.fd >= 0 &&
		    (i == ENDPOINTS ? control_step(&ep->client)
				    : service(&ep->client, i % LINK_COUNT, i >= LINK_COUNT))) {
			drop(i);
		}
	}
}
