//! Verbatim port of nqptp/nqptp-utilities.c (`open_sockets_at_port`,
//! `debug_print_buffer`, `get_device_id`, `get_self_clock_id`) behind an extern "C"
//! seam (`aircrab_*` symbols). Linux-only constants (targets are GNU/Linux
//! only); unsafe is confined to this seam module.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::os::fd::AsRawFd;

use crate::logging;
use crate::nctoh64;

// Linux constants (only the ones the hand-rolled getifaddrs extern below and
// the C-compatible socket records still need; resolution and sockets go
// through the stdlib).
const AF_INET: c_int = 2;
const AF_INET6: c_int = 10;
const AF_PACKET: u16 = 17;
const EACCES: c_int = 13;

pub const MAX_OPEN_SOCKETS: usize = 16;

#[repr(C)]
pub struct SocketInfo {
    pub number: c_int,
    pub port: u16,
    pub family: c_int,
}

#[repr(C)]
pub struct SocketsOpenBundle {
    pub sockets_open: c_uint,
    pub sockets: [SocketInfo; MAX_OPEN_SOCKETS],
}

// Prefix of struct ifaddrs: only the fields the C original reads.
#[repr(C)]
#[allow(clippy::struct_field_names)]
struct IfAddrs {
    ifa_next: *mut Self,
    ifa_name: *mut c_char,
    ifa_flags: c_uint,
    ifa_addr: *mut c_void,
}

#[repr(C)]
#[allow(clippy::struct_field_names)]
struct SockAddrLl {
    sll_family: u16,
    sll_protocol: u16,
    sll_ifindex: c_int,
    sll_hatype: u16,
    sll_pkttype: u8,
    sll_halen: u8,
    sll_addr: [u8; 8],
}

/// Safe iterator over the C-owned `getifaddrs` linked list.
struct IfAddrsIter<'a> {
    cur: *mut IfAddrs,
    _m: std::marker::PhantomData<&'a IfAddrs>,
}

impl<'a> Iterator for IfAddrsIter<'a> {
    type Item = &'a IfAddrs;
    fn next(&mut self) -> Option<&'a IfAddrs> {
        if self.cur.is_null() {
            return None;
        }
        let r = unsafe { &*self.cur };
        self.cur = r.ifa_next;
        Some(r)
    }
}

impl IfAddrs {
    /// The `AF_PACKET` link-layer address of this entry, if it has one.
    #[allow(clippy::missing_const_for_fn)]
    fn link_addr(&self) -> Option<&SockAddrLl> {
        if self.ifa_addr.is_null() {
            return None;
        }
        let family = unsafe { *(self.ifa_addr as *const u16) };
        if family == AF_PACKET {
            Some(unsafe { &*(self.ifa_addr as *const SockAddrLl) })
        } else {
            None
        }
    }
}

// getifaddrs is not covered by rustix, nix or the stdlib, so it stays as a
// hand-rolled extern (the only remaining one in this module). Name resolution
// uses std::net::ToSocketAddrs and sockets use std::net::UdpSocket instead of
// getaddrinfo + rustix.
unsafe extern "C" {
    fn getifaddrs(ifap: *mut *mut IfAddrs) -> c_int;
    fn freeifaddrs(ifa: *mut IfAddrs);
}

/// Bind one UDP socket to `addr`, nonblocking. Returns the raw fd on success.
/// The C original never closes these sockets, so the `UdpSocket` is leaked on
/// success (and dropped on failure, which the C leaks — observable behavior is
/// identical since only successful sockets are recorded).
fn try_open_one(addr: SocketAddr) -> Option<c_int> {
    let sock = UdpSocket::bind(addr).ok()?;
    // No IPV6_V6ONLY anywhere: a v6 socket keeps the Linux default (dual-stack),
    // so one wildcard v6 socket receives native IPv6 and v4-mapped IPv4 traffic.
    sock.set_nonblocking(true).ok()?;
    let fd = sock.as_raw_fd();
    std::mem::forget(sock);
    Some(fd)
}

/// C: `open_sockets_at_port`. Opens UDP sockets bound to `port` and records
/// them in `bundle`. Resolution uses the stdlib (`ToSocketAddrs`).
///
/// Deliberate divergence from the C original (which sets `IPV6_V6ONLY` and
/// keeps separate v4 and v6 sockets): the wildcard case binds the v6
/// unspecified address first, dual-stack, so a single socket serves both
/// families — IPv4 senders arrive as v4-mapped IPv6 addresses and are
/// normalized back to plain IPv4 in the `nqptp.c` receive path. The v4
/// wildcard bind is attempted second and fails with `EADDRINUSE` behind the
/// dual-stack bind; it only succeeds when IPv6 is unavailable (or the system
/// wide `bindv6only` sysctl is set, in which case both sockets are kept and
/// each family is served natively).
pub fn open_sockets_at_port(node: Option<&CStr>, port: u16, bundle: &mut SocketsOpenBundle) {
    let addrs: Vec<SocketAddr> = node.map_or_else(
        || {
            vec![
                SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), port),
                SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port),
            ]
        },
        |n| {
            let host = n.to_string_lossy();
            match (host.as_ref(), port).to_socket_addrs() {
                Ok(iter) => iter.collect(),
                Err(e) => logging::die(format!("cannot resolve {host}: {e}")),
            }
        },
    );

    let mut sockets_opened: c_int = 0;
    for addr in addrs {
        if let Some(fd) = try_open_one(addr) {
            let idx = bundle.sockets_open as usize;
            bundle.sockets[idx] = SocketInfo {
                number: fd,
                port,
                family: if addr.is_ipv4() { AF_INET } else { AF_INET6 },
            };
            bundle.sockets_open += 1;
            sockets_opened += 1;
        }
    }
    if sockets_opened == 0 {
        let e = std::io::Error::last_os_error();
        let raw = e.raw_os_error().unwrap_or(0);
        if raw == EACCES {
            logging::die(format!("nqptp does not have permission to access port {port}. It must (a) [Linux only] have been given CAP_NET_BIND_SERVICE capabilities using e.g. setcap or systemd's AmbientCapabilities, or (b) start as root."));
        }
        logging::die(format!(
            "nqptp is unable to listen on port {port}. The error is: {raw}, \"{e}\"."
        ));
    }
}

/// The hex-dump body the C original builds in `obf` (sender prefix plus
/// space-separated hex bytes with " | ", " || ", " " separators).
fn format_obf(sender: &str, buf: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(sender.len() + 1 + buf.len() * 4 + 1);
    s.push_str(sender);
    s.push(' ');
    for (i, &b) in buf.iter().enumerate() {
        write!(s, "{b:02X}").expect("writing to a String cannot fail");
        if i != buf.len() - 1 {
            if i % 32 == 31 {
                s.push_str(" || ");
            } else if i % 16 == 15 {
                s.push_str(" | ");
            } else if i % 4 == 3 {
                s.push(' ');
            }
        }
    }
    s
}

/// Packet-type labels from the C switch in `debug_print_buffer`.
const MESSAGE_LABELS: &[(u8, &str)] = &[
    (0x10, "SYNC"),
    (0x18, "FLUP"),
    (0x19, "DRSP"),
    (0x1B, "ANNC"),
    (0x1C, "SGNL"),
];

/// C: `debug_print_buffer`. None when hidden (`debug_level()` < level); known
/// packet types log at `level`, anything else logs at level 1 as XXXX.
fn debug_buffer_message(level: c_int, sender: &str, buf: &[u8]) -> Option<(c_int, String)> {
    if logging::debug_level() < level {
        return None;
    }
    let obf = format_obf(sender, buf);
    let first = buf.first().copied().unwrap_or(0);
    let (msg_level, msg) = match MESSAGE_LABELS.iter().find(|&&(b, _)| b == first) {
        Some(&(_, label)) => (level, format!("{label}: \"{obf}\".")),
        None => (1, format!("XXXX  \"{obf}\".")),
    };
    Some((msg_level, msg))
}

pub fn debug_print_buffer(level: c_int, sender: &str, buf: &[u8]) {
    if let Some((msg_level, msg)) = debug_buffer_message(level, sender, buf) {
        logging::log_debug(msg_level, msg);
    }
}

/// C: `get_device_id`. Clears `id` up to `*int_length`, then copies the first
/// non-loopback `AF_PACKET` MAC address into it. Returns 0 when one was found.
pub fn get_device_id(id: &mut [u8], int_length: &mut c_int) -> c_int {
    let mut max_length = *int_length;
    let mut response = -1;
    for b in id.iter_mut().take(max_length.max(0).cast_unsigned() as usize) {
        *b = 0;
    }
    let mut ifaddr: *mut IfAddrs = std::ptr::null_mut();
    if unsafe { getifaddrs(std::ptr::addr_of_mut!(ifaddr)) } != -1 {
        let mut found = false;
        for ifa in (IfAddrsIter {
            cur: ifaddr,
            _m: std::marker::PhantomData,
        }) {
            if found {
                break;
            }
            if let Some(s) = ifa.link_addr()
                && logging::c_str(ifa.ifa_name) != "lo"
            {
                found = true;
                let halen = c_int::from(s.sll_halen);
                if max_length == 0 || halen < max_length {
                    max_length = halen;
                    *int_length = max_length;
                }
                let n = max_length.max(0).cast_unsigned() as usize;
                id[..n].copy_from_slice(&s.sll_addr[..n]);
            }
        }
        if found {
            response = 0;
        }
        unsafe { freeifaddrs(ifaddr) };
    }
    response
}

/// C: `get_self_clock_id`. Clock ID derived from the interface MAC, doctored to
/// an `EUI-64` when the MAC is 6 bytes (IEEE 1588 7.5.2.2.2 NOTE 2).
pub fn get_self_clock_id() -> u64 {
    let mut local_clock_id_size: c_int = 8;
    let mut local_clock_id = [0u8; 8];
    if get_device_id(&mut local_clock_id, &mut local_clock_id_size) == 0
        && local_clock_id_size == 6
    {
        local_clock_id[7] = local_clock_id[5];
        local_clock_id[6] = local_clock_id[4];
        local_clock_id[5] = local_clock_id[3];
        local_clock_id[3] = 0xFF;
        local_clock_id[4] = 0xFE;
    }
    nctoh64(&local_clock_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_open_sockets_at_port(
    node: *const c_char,
    port: u16,
    sockets_open_stuff: *mut SocketsOpenBundle,
) {
    if sockets_open_stuff.is_null() {
        return;
    }
    let node = if node.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(node) })
    };
    let bundle = unsafe { &mut *sockets_open_stuff };
    open_sockets_at_port(node, port, bundle);
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_debug_print_buffer(
    level: c_int,
    sender: *mut c_char,
    buf: *mut c_char,
    buf_len: usize,
) {
    let sender = logging::c_str(sender.cast_const());
    if buf.is_null() && buf_len > 0 {
        return;
    }
    let buf = unsafe { std::slice::from_raw_parts(buf as *const u8, buf_len) };
    debug_print_buffer(level, &sender, buf);
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_get_device_id(id: *mut u8, int_length: *mut c_int) -> c_int {
    if id.is_null() || int_length.is_null() {
        return -1;
    }
    let max = unsafe { *int_length };
    let slice = unsafe { std::slice::from_raw_parts_mut(id, max.max(0).cast_unsigned() as usize) };
    let mut len = max;
    let r = get_device_id(slice, &mut len);
    unsafe { *int_length = len };
    r
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_get_self_clock_id() -> u64 {
    get_self_clock_id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obf_small_buffer() {
        // C groups 4 hex bytes: the separator is emitted after byte indices
        // 3, 7, 11 (mod 4 == 3), so short buffers have no separators at all
        assert_eq!(format_obf("ab", &[0x00, 0x01, 0xFF]), "ab 0001FF");
    }

    #[test]
    fn obf_separators() {
        let buf: Vec<u8> = (0u8..17).collect();
        assert_eq!(
            format_obf("s", &buf),
            "s 00010203 04050607 08090A0B 0C0D0E0F | 10"
        );
        let buf32: Vec<u8> = (0u8..33).collect();
        assert!(format_obf("s", &buf32).ends_with("1C1D1E1F || 20"));
    }

    #[test]
    fn message_type_prefixes() {
        let _g = crate::DEBUG_LEVEL_TEST_LOCK.lock().unwrap();
        logging::debug_init(9, 0, 0, 0);
        for &(first, label) in MESSAGE_LABELS {
            let (lvl, msg) =
                debug_buffer_message(2, "x", &[first]).expect("visible at debug level 9");
            assert_eq!(lvl, 2, "known packet type logs at the requested level");
            assert!(msg.starts_with(&format!("{label}: \"")), "{msg}");
        }
        let (lvl, msg) = debug_buffer_message(2, "x", &[0x77]).expect("unknown type visible");
        assert_eq!(lvl, 1, "unknown packet type logs at level 1");
        assert!(msg.starts_with("XXXX  \""), "{msg}");
        logging::debug_init(2, 0, 0, 0);
        assert!(debug_buffer_message(5, "x", &[0x10]).is_none(), "gated by debug level");
        logging::debug_init(0, 0, 0, 0);
    }

    #[test]
    fn ifaddrs_iter_walks_synthetic_list() {
        const AF_INET: u16 = 2;
        #[repr(C)]
        struct FakeSockAddr {
            family: u16,
        }
        let ll_addr = SockAddrLl {
            sll_family: AF_PACKET,
            sll_protocol: 0,
            sll_ifindex: 2,
            sll_hatype: 0,
            sll_pkttype: 0,
            sll_halen: 6,
            sll_addr: [0x02, 0x00, 0x00, 0x00, 0x00, 0x01, 0, 0],
        };
        let inet_addr = FakeSockAddr { family: AF_INET };
        let mut eth0 = Box::new(IfAddrs {
            ifa_next: std::ptr::null_mut(),
            ifa_name: c"eth0".as_ptr().cast_mut(),
            ifa_flags: 0,
            ifa_addr: std::ptr::addr_of!(ll_addr).cast_mut().cast::<c_void>(),
        });
        let mut lo = Box::new(IfAddrs {
            ifa_next: std::ptr::null_mut(),
            ifa_name: c"lo".as_ptr().cast_mut(),
            ifa_flags: 0,
            ifa_addr: std::ptr::addr_of!(inet_addr).cast_mut().cast::<c_void>(),
        });
        let mut none_entry = Box::new(IfAddrs {
            ifa_next: std::ptr::null_mut(),
            ifa_name: c"dummy".as_ptr().cast_mut(),
            ifa_flags: 0,
            ifa_addr: std::ptr::null_mut(),
        });
        lo.ifa_next = &raw mut *none_entry;
        eth0.ifa_next = &raw mut *lo;
        let iter = IfAddrsIter {
            cur: &raw mut *eth0,
            _m: std::marker::PhantomData,
        };
        let names: Vec<String> = iter
            .map(|e| unsafe { CStr::from_ptr(e.ifa_name) }.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["eth0", "lo", "dummy"]);
        let first = &*eth0;
        let ll = first.link_addr().expect("AF_PACKET entry has a link addr");
        assert_eq!(ll.sll_halen, 6);
        assert_eq!(ll.sll_addr[..6], [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]);
        let second = unsafe { &*first.ifa_next };
        assert!(second.link_addr().is_none(), "AF_INET is not a link-layer addr");
        let third = unsafe { &*second.ifa_next };
        assert!(third.link_addr().is_none(), "null ifa_addr yields None");
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn device_id_and_clock_id_are_consistent() {
        let mut len: c_int = 64;
        let mut id = [0xAAu8; 64];
        let r = get_device_id(&mut id, &mut len);
        let again = get_self_clock_id();
        assert_eq!(again, get_self_clock_id(), "clock id must be stable");
        if r == 0 {
            assert!((1..=8).contains(&len));
            assert!(id[..len.cast_unsigned() as usize].iter().any(|&b| b != 0) || len == 0);
        }
    }
}
