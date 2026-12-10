/*
 * Seam shim: provides goodbye() by forwarding to the Rust port (aircrab-util
 * staticlib, aircrab_goodbye export). Used by the Rust build in place of
 * nqptp-goodbye.c.
 */
#include "nqptp-clock-sources.h"
#include "nqptp-utilities.h"
#include "aircrab_util_seam.h"

extern sockets_open_bundle sockets_open_stuff;
extern int epoll_fd;

void goodbye(void) { aircrab_goodbye(&sockets_open_stuff, clients, epoll_fd); }
