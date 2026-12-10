/*
 * goodbye() extracted from nqptp.c for the pure-C build; the Rust build uses
 * nqptp_goodbye_shim.c, which forwards to aircrab_goodbye in the aircrab-util
 * staticlib.
 */
#include "debug.h"
#include "nqptp-clock-sources.h"
#include "nqptp-utilities.h"

#include <unistd.h> // close

extern sockets_open_bundle sockets_open_stuff;
extern int epoll_fd;

void goodbye(void) {
  // close any open sockets
  unsigned int i;
  for (i = 0; i < sockets_open_stuff.sockets_open; i++)
    close(sockets_open_stuff.sockets[i].number);

  // unmap and unlink every client's own shared memory interface. There is no
  // separate daemon-wide region any more -- a client that uses the default
  // name simply gets a client record called NQPTP_INTERFACE_NAME.
  delete_clients();

  if (epoll_fd != -1)
    close(epoll_fd);

  debug(1, "goodbye");
}
