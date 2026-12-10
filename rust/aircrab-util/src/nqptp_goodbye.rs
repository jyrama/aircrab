//! Port of `goodbye()` from nqptp/nqptp.c behind an extern "C" seam.

use std::ffi::c_int;

use crate::nqptp_clock_sources::{ClientRecord, MAX_CLIENTS, delete_clients};
use crate::nqptp_utilities::SocketsOpenBundle;

pub fn goodbye(sockets_open_stuff: &mut SocketsOpenBundle, clients: &mut [ClientRecord], epoll_fd: c_int) {
    for socket in sockets_open_stuff.sockets.iter_mut().take(sockets_open_stuff.sockets_open as usize) {
        unsafe { rustix::io::close(socket.number) };
    }
    delete_clients(clients);
    if epoll_fd != -1 {
        unsafe { rustix::io::close(epoll_fd) };
    }
    tracing::debug!("goodbye");
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_goodbye(
    sockets_open_stuff: *mut SocketsOpenBundle,
    clients: *mut ClientRecord,
    epoll_fd: c_int,
) {
    if sockets_open_stuff.is_null() || clients.is_null() {
        return;
    }
    unsafe {
        goodbye(
            &mut *sockets_open_stuff,
            std::slice::from_raw_parts_mut(clients, MAX_CLIENTS),
            epoll_fd,
        );
    }
}
