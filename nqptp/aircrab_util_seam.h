/*
 * Prototypes for the aircrab-util Rust seam (rust/aircrab-util staticlib,
 * aircrab_* extern "C" exports). Included by the C shims and the differential
 * harness so these declarations live in exactly one place.
 */
#ifndef AIRCRAB_UTIL_SEAM_H
#define AIRCRAB_UTIL_SEAM_H

#include <inttypes.h>
#include <stddef.h>
#include <sys/types.h> // ssize_t

#include "nqptp-utilities.h"      // sockets_open_bundle
#include "nqptp-clock-sources.h"  // client_record, clock_source_private_data

/* general-utilities.c port */
uint64_t aircrab_nctoh64(const uint8_t *p);
uint32_t aircrab_nctohl(const uint8_t *p);
uint16_t aircrab_nctohs(const uint8_t *p);
uint64_t aircrab_ntoh64(uint64_t n);
uint64_t aircrab_get_time_now(void);

/* nqptp-utilities.c port */
void aircrab_open_sockets_at_port(const char *node, uint16_t port, sockets_open_bundle *sockets_open_stuff);
void aircrab_debug_print_buffer(int level, char *sender, char *buf, size_t buf_len);
int aircrab_get_device_id(uint8_t *id, int *int_length);
uint64_t aircrab_get_self_clock_id(void);

/* nqptp-clock-sources.c port (the clients[] array itself stays a C global in
 * nqptp_clock_sources_shim.c; these take it as a pointer) */
const char *aircrab_get_client_name(const client_record *clients, int client_id);
int aircrab_client_is_in_use(const client_record *clients, int client_id);
int aircrab_find_clock_source_record(const char *sender_string, clock_source_private_data *clocks_private_info);
void aircrab_update_master_clock_info(const client_record *clients, int client_id, uint64_t master_clock_id,
                                      const char *ip, uint64_t local_time, uint64_t local_to_master_offset,
                                      uint64_t clock_change_offset, uint64_t mastership_start_time);

/* nqptp.c goodbye() port */
void aircrab_goodbye(sockets_open_bundle *sockets_open_stuff, client_record *clients, int epoll_fd);

/* nqptp.c send_awakening_announcement_sequence() port */
void aircrab_send_awakening_announcement_sequence(uint64_t clock_id, const char *clock_ip, int ip_family,
                                                 uint8_t priority1, uint8_t priority2,
                                                 const sockets_open_bundle *sockets_open_stuff,
                                                 uint16_t ptp_general_port);

/* nqptp-message-handlers.c handle_control_port_messages() port */
void aircrab_handle_control_port_messages(char *buf, ssize_t recv_len, uint64_t reception_time,
                                          client_record *clients);

/* logging.rs: runtime log format preset and journald backend selection */
int aircrab_set_log_format(const char *name);
void aircrab_set_log_systemd(void);
void aircrab_init_logging(void);

#endif
