/*
 * Seam shim: provides the general-utilities.h symbols by forwarding to the
 * Rust port (rust/aircrab-nqptp-util staticlib, aircrab_* exports). Used by
 * build-rust.sh to link nqptp against the Rust implementation instead of
 * general-utilities.c.
 */
#include "general-utilities.h"

void aircrab_hcton64(uint64_t num, uint8_t *p);
uint64_t aircrab_nctoh64(const uint8_t *p);
uint32_t aircrab_nctohl(const uint8_t *p);
uint16_t aircrab_nctohs(const uint8_t *p);
uint64_t aircrab_ntoh64(uint64_t n);
uint64_t aircrab_timespec_to_ns(int64_t tv_sec, int64_t tv_nsec);
uint64_t aircrab_get_time_now(void);
int aircrab_shm_ftruncate(int fd, long length);

void hcton64(uint64_t num, uint8_t *p) { aircrab_hcton64(num, p); }

uint64_t nctoh64(const uint8_t *p) { return aircrab_nctoh64(p); }

uint32_t nctohl(const uint8_t *p) { return aircrab_nctohl(p); }

uint16_t nctohs(const uint8_t *p) { return aircrab_nctohs(p); }

uint64_t ntoh64(const uint64_t n) { return aircrab_ntoh64(n); }

uint64_t timespec_to_ns(struct timespec *tn) {
  return aircrab_timespec_to_ns((int64_t)tn->tv_sec, (int64_t)tn->tv_nsec);
}

uint64_t get_time_now(void) { return aircrab_get_time_now(); }

int shm_ftruncate(int fd, off_t length) { return aircrab_shm_ftruncate(fd, (long)length); }
