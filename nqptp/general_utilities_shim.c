/*
 * Seam shim: provides the general-utilities.h symbols by forwarding to the
 * Rust port (rust/aircrab-util staticlib, aircrab_* exports). Used by
 * build-rust.sh to link nqptp against the Rust implementation instead of
 * general-utilities.c.
 */
#include "general-utilities.h"
#include "aircrab_util_seam.h"

void hcton64(uint64_t num, uint8_t *p) { aircrab_hcton64(num, p); }

uint64_t nctoh64(const uint8_t *p) { return aircrab_nctoh64(p); }

uint32_t nctohl(const uint8_t *p) { return aircrab_nctohl(p); }

uint16_t nctohs(const uint8_t *p) { return aircrab_nctohs(p); }

uint64_t ntoh64(const uint64_t n) { return aircrab_ntoh64(n); }

uint64_t get_time_now(void) { return aircrab_get_time_now(); }

int shm_ftruncate(int fd, off_t length) { return aircrab_shm_ftruncate(fd, (long)length); }
