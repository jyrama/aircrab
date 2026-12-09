/*
 * Seam shim: provides the nqptp-clock-sources.h functions by forwarding to
 * the Rust port (rust/aircrab-util staticlib, aircrab_* exports). The
 * clients[] array stays a C global here (nqptp.c and nqptp-message-handlers.c
 * access it directly) and is passed to the Rust side as a pointer. Used by
 * the real autotools build and by the rust-check harness instead of
 * nqptp-clock-sources.c.
 */
#include "nqptp-clock-sources.h"
#include "aircrab_util_seam.h"

client_record clients[MAX_CLIENTS];

const char *get_client_name(int client_id) { return aircrab_get_client_name(clients, client_id); }

int client_is_in_use(int client_id) { return aircrab_client_is_in_use(clients, client_id); }

int get_client_id(char *client_shared_memory_interface_name) {
  return aircrab_get_client_id(clients, client_shared_memory_interface_name);
}

int delete_client(int client_id) { return aircrab_delete_client(clients, client_id); }

int delete_clients(void) { return aircrab_delete_clients(clients); }

int find_clock_source_record(char *sender_string, clock_source_private_data *clocks_private_info) {
  return aircrab_find_clock_source_record(sender_string, clocks_private_info);
}

int create_clock_source_record(char *sender_string, clock_source_private_data *clocks_private_info) {
  return aircrab_create_clock_source_record(sender_string, clocks_private_info);
}

void update_master_clock_info(int client_id, uint64_t master_clock_id, const char *ip,
                              uint64_t local_time, uint64_t local_to_master_offset,
                              uint64_t clock_change_offset, uint64_t mastership_start_time) {
  aircrab_update_master_clock_info(clients, client_id, master_clock_id, ip, local_time,
                                   local_to_master_offset, clock_change_offset, mastership_start_time);
}
