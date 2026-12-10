//! Port of `send_awakening_announcement_sequence()` from nqptp/nqptp.c behind
//! an extern "C" seam. Packed PTP structs mirror nqptp-ptp-definitions.h.

use std::ffi::{CStr, CString, c_char, c_int};
use std::time::Duration;

use rustix::fd::BorrowedFd;
use rustix::net::addr::{SocketAddrLen, SocketAddrStorage};
use rustix::net::{SendFlags, SocketAddrAny, sendto};

use crate::nqptp_utilities::{AddrInfo, SocketsOpenBundle, freeaddrinfo, get_self_clock_id, getaddrinfo};

const AF_UNSPEC: c_int = 0;
const AF_INET: c_int = 2;
const AF_INET6: c_int = 10;
const SOCK_DGRAM: c_int = 2;
const AI_ADDRCONFIG: c_int = 0x0020;

// enum messageType in nqptp-ptp-definitions.h: Sync=0 .. Announce=11.
const ANNOUNCE: u8 = 11;

#[repr(C, packed)]
struct PtpCommonMessageHeader {
    transport_specific_and_message_id: u8,
    reserved_and_version_ptp: u8,
    message_length: u16,
    domain_number: u8,
    reserved_b: u8,
    flags: u16,
    correction_field: u64,
    reserved_l: u32,
    clock_identity: [u8; 8],
    source_port_id: u16,
    sequence_id: u16,
    control_field: u8,
    log_message_period: u8,
}

#[repr(C, packed)]
struct PtpAnnounce {
    origin_timestamp: [u8; 10],
    current_utc_offset: u16,
    reserved1: u8,
    grandmaster_priority1: u8,
    grandmaster_clock_quality: u32,
    grandmaster_priority2: u8,
    grandmaster_identity: [u8; 8],
    steps_removed: u16,
    time_source: u8,
}

#[repr(C, packed)]
struct PtpAnnounceMessage {
    header: PtpCommonMessageHeader,
    announce: PtpAnnounce,
}

const fn family_name(ip_family: c_int) -> &'static str {
    if ip_family == AF_INET {
        "IPv4"
    } else if ip_family == AF_INET6 {
        "IPv6"
    } else {
        "Unknown"
    }
}

#[allow(clippy::similar_names)] // parameter names mirror the C original (clock_id, clock_ip)
pub fn send_awakening_announcement_sequence(
    clock_id: u64,
    clock_ip: &CStr,
    ip_family: c_int,
    priority1: u8,
    priority2: u8,
    sockets_open_stuff: &SocketsOpenBundle,
    ptp_general_port: u16,
) {
    let mut msg: Box<PtpAnnounceMessage> = Box::new(unsafe { std::mem::zeroed() });
    let total_len = std::mem::size_of::<PtpAnnounceMessage>();

    let my_clock_id = get_self_clock_id();
    msg.header.transport_specific_and_message_id = 0x10 + ANNOUNCE;
    msg.header.reserved_and_version_ptp = 0x02;
    msg.header.message_length = u16::try_from(total_len).expect("announce message fits in u16");
    msg.header.flags = 0x0408_u16.to_be();
    msg.header.clock_identity = my_clock_id.to_be_bytes();
    msg.header.source_port_id = 32776_u16.to_be();
    msg.header.control_field = 0x05;
    msg.header.log_message_period = 0xFE;
    msg.announce.current_utc_offset = 37_u16.to_be();
    msg.announce.grandmaster_identity = my_clock_id.to_be_bytes();
    let my_clock_quality = 0xf8fe_436a_u32;
    msg.announce.grandmaster_clock_quality = my_clock_quality.to_be();
    if priority1 > 2 {
        msg.announce.grandmaster_priority1 = priority1 - 1;
        msg.announce.grandmaster_priority2 = priority2;
    } else {
        tracing::warn!(
            "Cannot select a suitable priority for pinging clock {clock_id:x} at {}.",
            clock_ip.to_string_lossy()
        );
        msg.announce.grandmaster_priority1 = 248;
        msg.announce.grandmaster_priority2 = 248;
    }
    msg.announce.time_source = 160;

    let mut s = 0;
    for socket in &sockets_open_stuff.sockets[..sockets_open_stuff.sockets_open as usize] {
        if socket.port == ptp_general_port && socket.family == ip_family {
            s = socket.number;
        }
    }
    if s == 0 {
        tracing::debug!(
            "sending socket not found for clock {clock_id:x} at {}, family {}.",
            clock_ip.to_string_lossy(),
            family_name(ip_family)
        );
        return;
    }

    let portname = CString::new(format!("{ptp_general_port}")).expect("port number has no NUL");
    let hints = AddrInfo {
        ai_flags: AI_ADDRCONFIG,
        ai_family: AF_UNSPEC,
        ai_socktype: SOCK_DGRAM,
        ai_protocol: 0,
        ai_addrlen: 0,
        ai_addr: std::ptr::null_mut(),
        ai_canonname: std::ptr::null_mut(),
        ai_next: std::ptr::null_mut(),
    };
    let mut res: *mut AddrInfo = std::ptr::null_mut();
    let err = unsafe { getaddrinfo(clock_ip.as_ptr(), portname.as_ptr(), &raw const hints, &raw mut res) };
    if err != 0 {
        tracing::debug!("failed to resolve remote socket address (err={err})");
        return;
    }
    unsafe {
        let addr = SocketAddrAny::read(
            (*res).ai_addr.cast::<SocketAddrStorage>(),
            (*res).ai_addrlen as SocketAddrLen,
        );
        let bytes = std::slice::from_raw_parts(std::ptr::addr_of!(*msg).cast::<u8>(), total_len);
        if let Err(e) = sendto(BorrowedFd::borrow_raw(s), bytes, SendFlags::empty(), &addr) {
            tracing::debug!("result of sendto is {e}.");
        }
        tracing::debug!(
            "Send awaken Announce message to clock \"{clock_id:x}\" at {} on {}.",
            clock_ip.to_string_lossy(),
            if ip_family == AF_INET6 { "IPv6" } else { "IPv4" }
        );

        if priority1 < 254 {
            msg.announce.grandmaster_priority1 = priority1 + 1;
        } else {
            tracing::warn!(
                "Cannot select a suitable priority for second ping of clock {clock_id:x} at {}.",
                clock_ip.to_string_lossy()
            );
            msg.announce.grandmaster_priority1 = 250;
        }

        msg.announce.grandmaster_priority2 = priority2;
        std::thread::sleep(Duration::from_millis(150));
        if let Err(e) = sendto(BorrowedFd::borrow_raw(s), bytes, SendFlags::empty(), &addr) {
            tracing::debug!("result of second sendto is {e}.");
        }
        freeaddrinfo(res);
    }
}

#[allow(clippy::similar_names)] // parameter names mirror the C original (clock_id, clock_ip)
#[unsafe(no_mangle)]
pub extern "C" fn aircrab_send_awakening_announcement_sequence(
    clock_id: u64,
    clock_ip: *const c_char,
    ip_family: c_int,
    priority1: u8,
    priority2: u8,
    sockets_open_stuff: *const SocketsOpenBundle,
    ptp_general_port: u16,
) {
    if clock_ip.is_null() || sockets_open_stuff.is_null() {
        return;
    }
    unsafe {
        send_awakening_announcement_sequence(
            clock_id,
            CStr::from_ptr(clock_ip),
            ip_family,
            priority1,
            priority2,
            &*sockets_open_stuff,
            ptp_general_port,
        );
    }
}
