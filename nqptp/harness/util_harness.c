/*
 * Differential harness: runs the original C nqptp/general-utilities.c and the
 * Rust port (rust/aircrab-util, linked as a staticlib) over the same
 * input corpus and fails on any output mismatch.
 */
#include "general-utilities.h"
#include "nqptp-utilities.h"
#include "debug.h"
#include "aircrab_util_seam.h"

#include <fcntl.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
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
    uint8_t cbuf[8], rbuf[8];
    memset(cbuf, 0xAA, sizeof(cbuf));
    memset(rbuf, 0xAA, sizeof(rbuf));
    hcton64(v, cbuf);
    aircrab_hcton64(v, rbuf);
    snprintf(what, sizeof(what), "hcton64(%" PRIx64 ") bytes", v);
    check(memcmp(cbuf, rbuf, 8) == 0, what);
    snprintf(what, sizeof(what), "nctoh64(hcton64(%" PRIx64 "))", v);
    check(nctoh64(cbuf) == aircrab_nctoh64(rbuf), what);
    snprintf(what, sizeof(what), "ntoh64(%" PRIx64 ")", v);
    check(ntoh64(v) == aircrab_ntoh64(v), what);
  }
  for (int i = 0; i < 100000; i++) {
    uint64_t v = next_rand();
    uint8_t cbuf[8], rbuf[8];
    hcton64(v, cbuf);
    aircrab_hcton64(v, rbuf);
    if (memcmp(cbuf, rbuf, 8) != 0 || nctoh64(cbuf) != aircrab_nctoh64(rbuf) ||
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

static void test_timespec(void) {
  static const int64_t secs[] = {0, 1, -1, 123456789, INT64_MAX / 2, INT64_MIN / 2};
  static const int64_t nsecs[] = {0, 1, 999999999, 987654321, -1};
  char what[128];
  for (size_t i = 0; i < sizeof(secs) / sizeof(secs[0]); i++) {
    for (size_t j = 0; j < sizeof(nsecs) / sizeof(nsecs[0]); j++) {
      struct timespec tn = {secs[i], nsecs[j]};
      uint64_t c = timespec_to_ns(&tn);
      uint64_t r = aircrab_timespec_to_ns(tn.tv_sec, tn.tv_nsec);
      snprintf(what, sizeof(what), "timespec_to_ns(%" PRId64 ", %" PRId64 ")", secs[i], nsecs[j]);
      check(c == r, what);
    }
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

static long file_size(const char *path) {
  struct stat st;
  if (stat(path, &st) != 0)
    return -1;
  return (long)st.st_size;
}

static void test_shm_ftruncate(void) {
  char cpath[] = "/tmp/aircrab-util-c-XXXXXX";
  char rpath[] = "/tmp/aircrab-util-r-XXXXXX";
  int cfd = mkstemp(cpath);
  int rfd = mkstemp(rpath);
  check(cfd >= 0 && rfd >= 0, "mkstemp");
  if (cfd < 0 || rfd < 0)
    return;
  char what[128];
  // grow from empty
  snprintf(what, sizeof(what), "shm_ftruncate grow ret");
  check(shm_ftruncate(cfd, 4096) == aircrab_shm_ftruncate(rfd, 4096), what);
  snprintf(what, sizeof(what), "shm_ftruncate grow size");
  check(file_size(cpath) == file_size(rpath) && file_size(cpath) == 4096, what);
  // already large enough: no-op, size unchanged
  snprintf(what, sizeof(what), "shm_ftruncate no-op ret");
  check(shm_ftruncate(cfd, 1024) == aircrab_shm_ftruncate(rfd, 1024), what);
  snprintf(what, sizeof(what), "shm_ftruncate no-op size");
  check(file_size(cpath) == file_size(rpath) && file_size(cpath) == 4096, what);
  // smaller request on a larger file: no-op, size unchanged (never shrinks)
  snprintf(what, sizeof(what), "shm_ftruncate smaller-request ret");
  check(shm_ftruncate(cfd, 512) == aircrab_shm_ftruncate(rfd, 512), what);
  snprintf(what, sizeof(what), "shm_ftruncate smaller-request size");
  check(file_size(cpath) == file_size(rpath) && file_size(cpath) == 4096, what);
  // bad fd
  snprintf(what, sizeof(what), "shm_ftruncate bad fd");
  check(shm_ftruncate(-1, 4096) == aircrab_shm_ftruncate(-1, 4096), what);
  close(cfd);
  close(rfd);
  unlink(cpath);
  unlink(rpath);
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

static void test_open_sockets_at_port(void) {
  // distinct high ports so the C and Rust calls do not collide
  sockets_open_bundle cb = {0}, rb = {0};
  open_sockets_at_port(NULL, 56011, &cb);
  aircrab_open_sockets_at_port(NULL, 56012, &rb);
  char what[128];
  snprintf(what, sizeof(what), "open_sockets_at_port opened some sockets");
  check(cb.sockets_open > 0 && cb.sockets_open == rb.sockets_open, what);
  unsigned int n = cb.sockets_open < rb.sockets_open ? cb.sockets_open : rb.sockets_open;
  for (unsigned int i = 0; i < n; i++) {
    snprintf(what, sizeof(what), "socket %u family", i);
    check(cb.sockets[i].family == rb.sockets[i].family, what);
    snprintf(what, sizeof(what), "socket %u fd valid", i);
    check(cb.sockets[i].number >= 0 && rb.sockets[i].number >= 0, what);
  }
  snprintf(what, sizeof(what), "socket port recorded");
  check(cb.sockets[0].port == 56011 && rb.sockets[0].port == 56012, what);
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
  int ri = aircrab_create_clock_source_record("FE80::1", rclocks);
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
  check(create_clock_source_record("not-an-ip", cclocks) == aircrab_create_clock_source_record("not-an-ip", rclocks) &&
            create_clock_source_record("not-an-ip", cclocks) == -1,
        what);
}

static void test_client_lifecycle(void) {
  char what[128];
  // the C reference and the Rust port share this global clients[] array
  int c1 = get_client_id("/aircrab-ut-c");
  int r1 = aircrab_get_client_id(clients, "/aircrab-ut-r");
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
  check(delete_client(c1) == 0 && aircrab_delete_client(clients, r1) == 0 &&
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
  test_timespec();
  test_get_time_now();
  test_shm_ftruncate();
  test_get_device_id();
  test_self_clock_id();
  test_open_sockets_at_port();
  test_debug_print_buffer_smoke();
  test_clock_source_records();
  test_client_lifecycle();
  printf("%d checks, %d failures\n", checks, failures);
  return failures == 0 ? 0 : 1;
}
