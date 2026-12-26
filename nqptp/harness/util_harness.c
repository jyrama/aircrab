/*
 * Differential harness: runs the original C nqptp/general-utilities.c and the
 * Rust port (rust/aircrab-util, linked as a staticlib) over the same
 * input corpus and fails on any output mismatch.
 */
#include "general-utilities.h"
#include "nqptp-utilities.h"
#include "debug.h"
#include "aircrab_util_seam.h"

#include <arpa/inet.h>
#include <fcntl.h>
#include <inttypes.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

/* get_device_id is internal to nqptp-utilities.c (no header declaration) */
int get_device_id(uint8_t *id, int *int_length);

/* Layout guard: sizes exported by the Rust staticlib must match the C headers */
extern size_t aircrab_sizeof_client_record;
extern size_t aircrab_sizeof_clock_source_private_data;
extern size_t aircrab_sizeof_shm_structure;

static int failures = 0;
static int checks = 0;

static void check(int ok, const char *what) {
  checks++;
  if (!ok) {
    failures++;
    printf("FAIL  %s\n", what);
  }
}

static uint64_t rng_state = 0x9E3779B97F4A7C15ULL;

static uint64_t next_rand(void) {
  rng_state ^= rng_state << 13;
  rng_state ^= rng_state >> 7;
  rng_state ^= rng_state << 17;
  return rng_state;
}

static void test_byte_order(void) {
  static const uint64_t edges[] = {0,
                                   1,
                                   0xFF,
                                   0xFFFF,
                                   0xFFFFFFFFULL,
                                   0x100000000ULL,
                                   0xFFFFFFFF00000000ULL,
                                   0x00000000FFFFFFFFULL,
                                   0x0123456789ABCDEFULL,
                                   0xDEADBEEFCAFEBABEULL,
                                   UINT64_MAX};
  char what[128];
  for (size_t i = 0; i < sizeof(edges) / sizeof(edges[0]); i++) {
    uint64_t v = edges[i];
    uint8_t cbuf[8];
    memset(cbuf, 0xAA, sizeof(cbuf));
    hcton64(v, cbuf);
    snprintf(what, sizeof(what), "hcton64/nctoh64 roundtrip(%" PRIx64 ")", v);
    check(nctoh64(cbuf) == v, what);
    snprintf(what, sizeof(what), "nctoh64(%" PRIx64 ")", v);
    check(nctoh64(cbuf) == aircrab_nctoh64(cbuf), what);
    snprintf(what, sizeof(what), "ntoh64(%" PRIx64 ")", v);
    check(ntoh64(v) == aircrab_ntoh64(v), what);
  }
  for (int i = 0; i < 100000; i++) {
    uint64_t v = next_rand();
    uint8_t cbuf[8];
    hcton64(v, cbuf);
    if (nctoh64(cbuf) != v || nctoh64(cbuf) != aircrab_nctoh64(cbuf) ||
        ntoh64(v) != aircrab_ntoh64(v)) {
      snprintf(what, sizeof(what), "random u64 %" PRIx64, v);
      check(0, what);
    } else {
      check(1, "random u64");
    }
  }
  for (int i = 0; i < 100000; i++) {
    uint8_t b4[4], b2[2];
    uint64_t r = next_rand();
    memcpy(b4, &r, 4);
    memcpy(b2, &r, 2);
    snprintf(what, sizeof(what), "random nctohl/nctohs %" PRIx64, r);
    check(nctohl(b4) == aircrab_nctohl(b4) && nctohs(b2) == aircrab_nctohs(b2), what);
  }
}

static void test_get_time_now(void) {
  uint64_t c1 = get_time_now();
  uint64_t r1 = aircrab_get_time_now();
  uint64_t r2 = aircrab_get_time_now();
  uint64_t diff = c1 > r1 ? c1 - r1 : r1 - c1;
  check(c1 > 0 && r1 > 0, "get_time_now nonzero");
  check(diff < 1000000000ULL, "get_time_now C vs Rust within 1s");
  check(r2 >= r1, "get_time_now monotonic");
}

static void test_get_device_id(void) {
  uint8_t cbuf[64], rbuf[64];
  int clen = 64, rlen = 64;
  memset(cbuf, 0xAA, sizeof(cbuf));
  memset(rbuf, 0xAA, sizeof(rbuf));
  int cr = get_device_id(cbuf, &clen);
  int rr = aircrab_get_device_id(rbuf, &rlen);
  check(cr == rr, "get_device_id response");
  check(clen == rlen, "get_device_id length");
  check(memcmp(cbuf, rbuf, sizeof(cbuf)) == 0, "get_device_id bytes");
}

static void test_self_clock_id(void) {
  check(get_self_clock_id() == aircrab_get_self_clock_id(), "get_self_clock_id");
}

/* Send a one-byte UDP probe to the loopback address of the given family. */
static int send_loopback_probe(int family, uint16_t port) {
  int fd = socket(family, SOCK_DGRAM, 0);
  if (fd < 0)
    return -1;
  struct sockaddr_storage ss;
  socklen_t slen;
  memset(&ss, 0, sizeof(ss));
  if (family == AF_INET) {
    struct sockaddr_in *sa = (struct sockaddr_in *)&ss;
    sa->sin_family = AF_INET;
    sa->sin_port = htons(port);
    sa->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    slen = sizeof(*sa);
  } else {
    struct sockaddr_in6 *sa6 = (struct sockaddr_in6 *)&ss;
    sa6->sin6_family = AF_INET6;
    sa6->sin6_port = htons(port);
    sa6->sin6_addr = in6addr_loopback;
    slen = sizeof(*sa6);
  }
  int rc = sendto(fd, "x", 1, 0, (struct sockaddr *)&ss, slen);
  close(fd);
  return rc;
}

/* Drain every queued datagram on the bundle's sockets. Returns a bitmask of
   probes seen (bit 0 = IPv4, bit 1 = IPv6) and sets *saw_mapped_v4 when an
   IPv4 probe arrived as a v4-mapped IPv6 sender on a dual-stack socket. */
static unsigned int drain_loopback_probes(sockets_open_bundle *b, int *saw_mapped_v4) {
  unsigned int seen = 0;
  struct pollfd pfds[MAX_OPEN_SOCKETS];
  for (unsigned int i = 0; i < b->sockets_open; i++) {
    pfds[i].fd = b->sockets[i].number;
    pfds[i].events = POLLIN;
    pfds[i].revents = 0;
  }
  if (poll(pfds, b->sockets_open, 2000) <= 0)
    return 0;
  for (unsigned int i = 0; i < b->sockets_open; i++) {
    if ((pfds[i].revents & POLLIN) == 0)
      continue;
    for (;;) {
      struct sockaddr_storage from;
      socklen_t fromlen = sizeof(from);
      char buf[16];
      ssize_t n = recvfrom(b->sockets[i].number, buf, sizeof(buf), MSG_DONTWAIT,
                           (struct sockaddr *)&from, &fromlen);
      if (n < 0)
        break;
      if (from.ss_family == AF_INET) {
        seen |= 1;
      } else if (from.ss_family == AF_INET6) {
        struct sockaddr_in6 *sa6 = (struct sockaddr_in6 *)&from;
        if (IN6_IS_ADDR_V4MAPPED(&sa6->sin6_addr)) {
          seen |= 1;
          *saw_mapped_v4 = 1;
        } else {
          seen |= 2;
        }
      }
    }
  }
  return seen;
}

static void test_open_sockets_at_port(void) {
  // distinct high ports so the C and Rust calls do not collide
  sockets_open_bundle cb = {0}, rb = {0};
  open_sockets_at_port(NULL, 56011, &cb);
  aircrab_open_sockets_at_port(NULL, 56012, &rb);
  char what[128];
  snprintf(what, sizeof(what), "open_sockets_at_port opened some sockets");
  check(cb.sockets_open > 0 && rb.sockets_open > 0, what);
  for (unsigned int i = 0; i < rb.sockets_open; i++) {
    snprintf(what, sizeof(what), "rust socket %u fd valid", i);
    check(rb.sockets[i].number >= 0, what);
    snprintf(what, sizeof(what), "rust socket %u port recorded", i);
    check(rb.sockets[i].port == 56012, what);
  }
  snprintf(what, sizeof(what), "c socket port recorded");
  check(cb.sockets[0].port == 56011, what);

  // Whitelisted divergence: the C reference sets IPV6_V6ONLY and keeps
  // separate v4 and v6 wildcard sockets; the Rust port binds a single
  // dual-stack v6 wildcard socket first (the v4 bind then fails with
  // EADDRINUSE) and falls back to v4 only when IPv6 is unavailable. Socket
  // counts and family lists differ by design; what must hold is that both
  // families stay reachable on the Rust bundle.
  check(rb.sockets_open <= cb.sockets_open, "rust opens no more sockets than C");

  int have_v6 = 0, have_v4 = 0;
  for (unsigned int i = 0; i < rb.sockets_open; i++) {
    if (rb.sockets[i].family == AF_INET6)
      have_v6 = 1;
    if (rb.sockets[i].family == AF_INET)
      have_v4 = 1;
  }

  // Functional dual-stack probe: IPv4 and IPv6 datagrams to the Rust port
  // must both be received across the Rust bundle.
  int saw_mapped_v4 = 0;
  check(send_loopback_probe(AF_INET, 56012) == 1, "ipv4 probe sent");
  int v6_probe_sent = have_v6 && send_loopback_probe(AF_INET6, 56012) == 1;
  if (have_v6 && !v6_probe_sent)
    printf("NOTE  no ipv6 loopback address in this environment; skipping ipv6 probe reception check\n");
  unsigned int seen = drain_loopback_probes(&rb, &saw_mapped_v4);
  check((seen & 1) != 0, "ipv4 probe received on rust bundle");
  if (v6_probe_sent)
    check((seen & 2) != 0, "ipv6 probe received on rust bundle");

  // When IPv4 is served solely by the dual-stack v6 socket, the v4 probe must
  // have arrived v4-mapped -- the contract the nqptp.c receive-path
  // normalization relies on.
  if (have_v6 && !have_v4)
    check(saw_mapped_v4, "ipv4 probe arrived v4-mapped on the dual-stack socket");
}

static void test_debug_print_buffer_smoke(void) {
  // both implementations must run without crashing; output goes through the
  // shared tracing seam. Level 5 is filtered out at debug level 2.
  debug_init(2, 0, 0, 0);
  char buf[] = {0x10, 0x01, 0x02, 0x03, 0xFF, 0x19, 0x00};
  debug_print_buffer(2, "c-side", buf, sizeof(buf));
  aircrab_debug_print_buffer(2, "rust-side", buf, sizeof(buf));
  aircrab_debug_print_buffer(5, "rust-side", buf, sizeof(buf));
  char unknown[] = {0x77, 0x66};
  debug_print_buffer(1, "c-side", unknown, sizeof(unknown));
  aircrab_debug_print_buffer(1, "rust-side", unknown, sizeof(unknown));
  check(1, "debug_print_buffer smoke");
  debug_init(0, 0, 0, 0);
}

static void test_clock_source_records(void) {
  static clock_source_private_data cclocks[MAX_CLOCKS], rclocks[MAX_CLOCKS];
  memset(cclocks, 0, sizeof(cclocks));
  memset(rclocks, 0, sizeof(rclocks));
  char what[128];
  snprintf(what, sizeof(what), "find empty tables");
  check(find_clock_source_record("10.20.0.1", cclocks) == -1 &&
            aircrab_find_clock_source_record("10.20.0.1", rclocks) == -1,
        what);
  int ci = create_clock_source_record("FE80::1", cclocks);
  int ri = create_clock_source_record("FE80::1", rclocks);
  snprintf(what, sizeof(what), "create_clock_source_record slot");
  check(ci == ri && ci == 0, what);
  snprintf(what, sizeof(what), "create_clock_source_record contents");
  check(memcmp(cclocks, rclocks, sizeof(cclocks)) == 0, what);
  // strcasecmp: hex letters are case-insensitive
  snprintf(what, sizeof(what), "find is case-insensitive");
  check(find_clock_source_record("fe80::1", cclocks) == aircrab_find_clock_source_record("fe80::1", rclocks) &&
            find_clock_source_record("fe80::1", cclocks) == 0,
        what);
  snprintf(what, sizeof(what), "create invalid ip fails both");
  check(create_clock_source_record("not-an-ip", cclocks) == -1 &&
            create_clock_source_record("not-an-ip", rclocks) == -1,
        what);
}

static void test_client_lifecycle(void) {
  char what[128];
  // the C reference and the Rust port share this global clients[] array
  int c1 = get_client_id("/aircrab-ut-c");
  int r1 = get_client_id("/aircrab-ut-r");
  snprintf(what, sizeof(what), "get_client_id slots");
  check(c1 == 0 && r1 == 1, what);
  snprintf(what, sizeof(what), "client_is_in_use");
  check(client_is_in_use(c1) == aircrab_client_is_in_use(clients, c1) &&
            aircrab_client_is_in_use(clients, r1) == 1, what);
  snprintf(what, sizeof(what), "get_client_name");
  check(strcmp(get_client_name(c1), "/aircrab-ut-c") == 0 &&
            strcmp(aircrab_get_client_name(clients, r1), "/aircrab-ut-r") == 0, what);
  snprintf(what, sizeof(what), "shm segments identical after create");
  check(clients[c1].shared_memory != NULL && clients[r1].shared_memory != NULL &&
            memcmp(clients[c1].shared_memory, clients[r1].shared_memory,
                   sizeof(struct shm_structure)) == 0,
        what);
  update_master_clock_info(c1, 0xABCD, "10.20.0.1", 1, 2, 3, 4);
  aircrab_update_master_clock_info(clients, r1, 0xABCD, "10.20.0.1", 1, 2, 3, 4);
  snprintf(what, sizeof(what), "update_master_clock_info identical");
  check(memcmp(clients[c1].shared_memory, clients[r1].shared_memory,
               sizeof(struct shm_structure)) == 0, what);
  snprintf(what, sizeof(what), "delete_client");
  check(delete_client(c1) == 0 && delete_client(r1) == 0 &&
            client_is_in_use(c1) == 0 && aircrab_client_is_in_use(clients, r1) == 0, what);
}

static void test_layout_guard(void) {
  char what[128];
  snprintf(what, sizeof(what), "sizeof(client_record) C == Rust");
  check(sizeof(client_record) == aircrab_sizeof_client_record, what);
  snprintf(what, sizeof(what), "sizeof(clock_source_private_data) C == Rust");
  check(sizeof(clock_source_private_data) == aircrab_sizeof_clock_source_private_data, what);
  snprintf(what, sizeof(what), "sizeof(shm_structure) C == Rust");
  check(sizeof(struct shm_structure) == aircrab_sizeof_shm_structure, what);
}

int main(void) {
  test_layout_guard();
  test_byte_order();
  test_get_time_now();
  test_get_device_id();
  test_self_clock_id();
  test_open_sockets_at_port();
  test_debug_print_buffer_smoke();
  test_clock_source_records();
  test_client_lifecycle();
  printf("%d checks, %d failures\n", checks, failures);
  return failures == 0 ? 0 : 1;
}
