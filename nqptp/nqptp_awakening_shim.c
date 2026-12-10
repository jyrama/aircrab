/*
 * Seam shim: provides send_awakening_announcement_sequence() by forwarding to
 * the Rust port (aircrab-util staticlib, aircrab_send_awakening_announcement_sequence
 * export). Used by the Rust build in place of nqptp-awakening.c.
 */
#include "nqptp.h"
#include "nqptp-utilities.h"
#include "aircrab_util_seam.h"

extern sockets_open_bundle sockets_open_stuff;

void send_awakening_announcement_sequence(const uint64_t clock_id, const char *clock_ip,
                                          const int ip_family, const uint8_t priority1,
                                          const uint8_t priority2) {
  aircrab_send_awakening_announcement_sequence(clock_id, clock_ip, ip_family, priority1, priority2,
                                               &sockets_open_stuff, ptp_general_port);
}
