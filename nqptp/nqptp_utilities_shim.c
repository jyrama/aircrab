/*
 * Seam shim: provides the nqptp-utilities.h symbols by forwarding to the
 * Rust port (rust/aircrab-util staticlib, aircrab_* exports). Used by the
 * real autotools build and by the rust-check harness to link nqptp against
 * the Rust implementation instead of nqptp-utilities.c.
 */
#include "nqptp-utilities.h"

void aircrab_open_sockets_at_port(const char *node, uint16_t port, sockets_open_bundle *sockets_open_stuff);
void aircrab_debug_print_buffer(int level, char *sender, char *buf, size_t buf_len);
int aircrab_get_device_id(uint8_t *id, int *int_length);
uint64_t aircrab_get_self_clock_id(void);

void open_sockets_at_port(const char *node, uint16_t port, sockets_open_bundle *sockets_open_stuff) {
  aircrab_open_sockets_at_port(node, port, sockets_open_stuff);
}

void debug_print_buffer(int level, char *sender, char *buf, size_t buf_len) {
  aircrab_debug_print_buffer(level, sender, buf, buf_len);
}

int get_device_id(uint8_t *id, int *int_length) { return aircrab_get_device_id(id, int_length); }

uint64_t get_self_clock_id(void) { return aircrab_get_self_clock_id(); }
