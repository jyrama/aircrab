/*
 * Seam shim: provides handle_control_port_messages() by forwarding to the Rust
 * port (aircrab-util staticlib, aircrab_handle_control_port_messages export).
 * Used by the Rust build in place of nqptp-control-port.c.
 */
#include "nqptp-clock-sources.h"
#include "nqptp-message-handlers.h"
#include "aircrab_util_seam.h"

void handle_control_port_messages(char *buf, ssize_t recv_len, uint64_t reception_time) {
  aircrab_handle_control_port_messages(buf, recv_len, reception_time, clients);
}
