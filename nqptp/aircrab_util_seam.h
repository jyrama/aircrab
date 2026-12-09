/*
 * Prototypes for the aircrab-util Rust seam (rust/aircrab-util staticlib,
 * aircrab_* extern "C" exports). Included by the C shims and the differential
 * harness so these declarations live in exactly one place.
 */
#ifndef AIRCRAB_UTIL_SEAM_H
#define AIRCRAB_UTIL_SEAM_H

#include <inttypes.h>
#include <stddef.h>

#include "nqptp-utilities.h" // sockets_open_bundle

/* general-utilities.c port */
void aircrab_hcton64(uint64_t num, uint8_t *p);
uint64_t aircrab_nctoh64(const uint8_t *p);
uint32_t aircrab_nctohl(const uint8_t *p);
uint16_t aircrab_nctohs(const uint8_t *p);
uint64_t aircrab_ntoh64(uint64_t n);
uint64_t aircrab_timespec_to_ns(int64_t tv_sec, int64_t tv_nsec);
uint64_t aircrab_get_time_now(void);
int aircrab_shm_ftruncate(int fd, long length);

/* nqptp-utilities.c port */
void aircrab_open_sockets_at_port(const char *node, uint16_t port, sockets_open_bundle *sockets_open_stuff);
void aircrab_debug_print_buffer(int level, char *sender, char *buf, size_t buf_len);
int aircrab_get_device_id(uint8_t *id, int *int_length);
uint64_t aircrab_get_self_clock_id(void);

#endif
