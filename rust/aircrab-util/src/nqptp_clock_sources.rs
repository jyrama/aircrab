//! Verbatim port of nqptp/nqptp-clock-sources.c (client shm lifecycle and
//! per-client clock-source records) behind an extern "C" seam (`aircrab_*`
//! symbols). The `clients[]` array itself stays a C global in the shim; the
//! Rust functions take it as a pointer. shm/mmap/umask go through rustix;
//! getaddrinfo is shared with `nqptp_utilities` (hand-rolled extern, not covered
//! by `rustix`/`nix`). Struct layouts mirror nqptp-shm-structures.h /
//! nqptp-clock-sources.h exactly (the `shm_structure` one is the SMI v11 ABI).

// C-ABI seam code: index/pointer casts are inherent to the FFI boundary.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::ptr_cast_constness,
    clippy::missing_const_for_fn,
    clippy::option_if_let_else
)]

use std::ffi::{CStr, c_char, c_int, c_void};
#[cfg(not(miri))]
use std::os::fd::AsRawFd;
use std::sync::atomic::{Ordering, fence};

#[cfg(not(miri))]
use rustix::mm::{MapFlags, ProtFlags};
#[cfg(not(miri))]
use rustix::shm::{Mode, OFlags};

use crate::logging;
#[cfg(not(miri))]
use crate::nqptp_utilities::{AddrInfo, AddrInfoIter, freeaddrinfo, getaddrinfo};
#[cfg(not(miri))]
use crate::shm_ftruncate;

pub const MAX_CLIENTS: usize = 16;
pub const MAX_CLOCKS: usize = 64;
pub const NQPTP_SHM_STRUCTURES_VERSION: u16 = 11;

// enum clock_flags { clock_is_in_use, clock_is_master } -- bit index 0
const CLOCK_IS_IN_USE: u8 = 1 << 0;
// getaddrinfo hint (Linux)
const AI_NUMERICHOST: c_int = 4;
const AF_UNSPEC: c_int = 0;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShmStructureSet {
    pub master_clock_id: u64,
    pub local_time: u64,
    pub local_to_master_time_offset: u64,
    pub clock_change_offset: u64,
    pub master_clock_start_time: u64,
}

#[repr(C)]
pub struct ShmStructure {
    pub version: u16,
    pub main: ShmStructureSet,
    pub secondary: ShmStructureSet,
}

#[repr(C)]
pub struct ClockSourcePrivateData {
    pub ip: [u8; 64],
    pub family: c_int,
    pub follow_up_number: c_int,
    pub announcements_without_followups: c_int,
    pub clock_id: u64,
    pub previous_offset: u64,
    pub previous_offset_time: u64,
    pub previous_offset_grandmaster: u64,
    pub previous_precise_origin_timestamp: u64,
    pub previous_follow_up_reception_time: u64,
    pub mastership_start_time: u64,
    pub time_of_last_use: u64,
    pub flags: u8,
    pub clock_port_number: u16,
    pub grandmaster_priority1: u8,
    pub grandmaster_quality: u32,
    pub grandmaster_class: u8,
    pub grandmaster_accuracy: u8,
    pub grandmaster_variance: u16,
    pub grandmaster_priority2: u8,
    pub grandmaster_identity: u64,
    pub steps_removed: u16,
    pub grandmaster_change_offset: i64,
    pub identical_previous_precise_origin_timestamp_count: c_int,
    pub wakeup_sent: c_int,
}

impl ClockSourcePrivateData {
    #[allow(dead_code)] // used by the shim-side init and tests
    const EMPTY: Self = Self {
        ip: [0; 64],
        family: 0,
        follow_up_number: 0,
        announcements_without_followups: 0,
        clock_id: 0,
        previous_offset: 0,
        previous_offset_time: 0,
        previous_offset_grandmaster: 0,
        previous_precise_origin_timestamp: 0,
        previous_follow_up_reception_time: 0,
        mastership_start_time: 0,
        time_of_last_use: 0,
        flags: 0,
        clock_port_number: 0,
        grandmaster_priority1: 0,
        grandmaster_quality: 0,
        grandmaster_class: 0,
        grandmaster_accuracy: 0,
        grandmaster_variance: 0,
        grandmaster_priority2: 0,
        grandmaster_identity: 0,
        steps_removed: 0,
        grandmaster_change_offset: 0,
        identical_previous_precise_origin_timestamp_count: 0,
        wakeup_sent: 0,
    };
}

#[repr(C)]
pub struct ClientRecord {
    pub shm_fd: c_int,
    pub shared_memory: *mut ShmStructure,
    pub shm_interface_name: [u8; 64],
    pub clocks_private: [ClockSourcePrivateData; MAX_CLOCKS],
    pub clock_is_active: c_int,
    pub clock_validity_expiration_time: u64,
    pub reset_clock_smoothing: c_int,
}

impl ClientRecord {
    #[allow(dead_code)] // used by the shim-side init and tests
    const EMPTY: Self = Self {
        shm_fd: 0,
        shared_memory: std::ptr::null_mut(),
        shm_interface_name: [0; 64],
        clocks_private: [const { ClockSourcePrivateData::EMPTY }; MAX_CLOCKS],
        clock_is_active: 0,
        clock_validity_expiration_time: 0,
        reset_clock_smoothing: 0,
    };
}

/// strncpy(dst, src, n) semantics: copy up to n bytes, zero-pad the rest.
fn c_strncpy(dst: &mut [u8], src: &[u8]) {
    let n = dst.len();
    let mut i = 0;
    while i < n && i < src.len() {
        dst[i] = src[i];
        i += 1;
    }
    while i < n {
        dst[i] = 0;
        i += 1;
    }
}

/// NUL-terminated bytes of a C string.
fn c_bytes(p: *const c_char) -> &'static [u8] {
    if p.is_null() {
        return &[];
    }
    unsafe { CStr::from_ptr(p) }.to_bytes()
}

/// Bytes up to the first NUL of a fixed-size C char buffer.
fn c_buf_bytes(buf: &[u8]) -> &[u8] {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..end]
}

/// strcasecmp (ASCII case-insensitive) between a C string and a NUL-terminated byte buffer.
fn c_strcasecmp(a: *const c_char, b: &[u8]) -> bool {
    let x = c_bytes(a);
    let b = c_buf_bytes(b);
    x.len() == b.len() && x.iter().zip(b).all(|(c, d)| c.eq_ignore_ascii_case(d))
}

pub fn get_client_name(clients: &[ClientRecord], client_id: c_int) -> *const c_char {
    if (0..MAX_CLIENTS as c_int).contains(&client_id) {
        clients[client_id as usize].shm_interface_name.as_ptr().cast::<c_char>()
    } else {
        c"".as_ptr()
    }
}

pub fn client_is_in_use(clients: &[ClientRecord], client_id: c_int) -> c_int {
    if (0..MAX_CLIENTS as c_int).contains(&client_id) {
        c_int::from(clients[client_id as usize].shm_interface_name[0] != 0)
    } else {
        0
    }
}

pub fn get_client_id(clients: &mut [ClientRecord], name: *const c_char) -> c_int {
    let mut response = -1;
    if name.is_null() {
        logging::log_debug(1, "no client_shared_memory_interface_name".to_string());
        return -1;
    }
    let name_bytes = c_bytes(name);
    // first, see if you can find it anywhere (a stored name always fits the
    // 64-byte field NUL-terminated, so only shorter names can match)
    if name_bytes.len() < 64 {
        for (i, c) in clients.iter().enumerate() {
            if c.shm_interface_name[..name_bytes.len()] == *name_bytes
                && c.shm_interface_name[name_bytes.len()] == 0
            {
                response = i as c_int;
                break;
            }
        }
    }
    if response == -1 {
        // no match, so create one in the first vacant slot
        let slot = clients.iter().position(|c| c.shm_interface_name[0] == 0);
        let Some(i) = slot else {
            logging::log_debug(
                1,
                format!("could not create a client record for client \"{}\".", logging::c_str(name)),
            );
            return -1;
        };
        {
            response = i as c_int;
            let c = &mut clients[i];
            c_strncpy(&mut c.shm_interface_name, name_bytes);
            let smi_name = logging::c_str(name);
            logging::log_debug(2, format!("Create a shm interface named \"{smi_name}\""));
            c.shm_fd = -1;
            #[cfg(miri)]
            {
                let layout = std::alloc::Layout::new::<ShmStructure>();
                let ptr = unsafe { std::alloc::alloc_zeroed(layout) }.cast::<ShmStructure>();
                if ptr.is_null() {
                    logging::die(format!("failed to allocate shared memory \"{smi_name}\"."));
                }
                c.shared_memory = ptr;
            }
            #[cfg(not(miri))]
            {
                let old_umask = rustix::process::umask(Mode::from_raw_mode(0));
                let opened = rustix::shm::open(
                    unsafe { CStr::from_ptr(name) },
                    OFlags::RDWR | OFlags::CREATE,
                    Mode::from_raw_mode(0o666),
                );
                rustix::process::umask(old_umask);
                let Ok(owned) = opened else {
                    logging::die(format!("cannot open shared memory \"{smi_name}\"."));
                };
                let fd = owned.as_raw_fd();
                c.shm_fd = fd;
                if shm_ftruncate(fd, std::mem::size_of::<ShmStructure>() as i64) == -1 {
                    logging::die(format!("failed to set size of shared memory \"{smi_name}\"."));
                }
                let mapped = unsafe {
                    rustix::mm::mmap(
                        std::ptr::null_mut(),
                        std::mem::size_of::<ShmStructure>(),
                        ProtFlags::READ | ProtFlags::WRITE,
                        MapFlags::SHARED | MapFlags::LOCKED,
                        &owned,
                        0,
                    )
                };
                let Ok(ptr) = mapped else {
                    logging::die(format!("failed to mmap shared memory \"{smi_name}\"."));
                };
                c.shared_memory = ptr.cast::<ShmStructure>();
                drop(owned); // close(shm_fd) after mapping, like the C original
            }
            let ptr = c.shared_memory;
            // zero it
            unsafe { std::ptr::write_bytes(ptr, 0, 1) };
            unsafe { (*ptr).version = NQPTP_SHM_STRUCTURES_VERSION };
            // start this client with an empty timing peer group of its own
            c.clocks_private = [const { ClockSourcePrivateData::EMPTY }; MAX_CLOCKS];
            c.clock_is_active = 0;
            c.clock_validity_expiration_time = 0;
            c.reset_clock_smoothing = 0;
        }
    }
    logging::log_debug(
        2,
        format!("get_client_id \"{}\" response {response}", logging::c_str(name)),
    );
    response
}

pub fn delete_client(clients: &mut [ClientRecord], client_id: c_int) -> c_int {
    if !(0..MAX_CLIENTS as c_int).contains(&client_id) {
        return -1;
    }
    let mut response = 0;
    let c = &mut clients[client_id as usize];
    if c.shm_interface_name[0] != 0 {
        if !c.shared_memory.is_null() {
            #[cfg(miri)]
            unsafe {
                std::alloc::dealloc(
                    c.shared_memory.cast::<u8>(),
                    std::alloc::Layout::new::<ShmStructure>(),
                );
            }
            #[cfg(not(miri))]
            {
                let r = unsafe {
                    rustix::mm::munmap(c.shared_memory.cast::<c_void>(), std::mem::size_of::<ShmStructure>())
                };
                if r.is_err() {
                    logging::log_debug(1, "error unmapping shared memory".to_string());
                    response = -1;
                }
                let name = c.shm_interface_name;
                let name_ptr = name.as_ptr().cast::<c_char>();
                if rustix::shm::unlink(unsafe { CStr::from_ptr(name_ptr) }).is_err() {
                    logging::log_debug(
                        1,
                        format!("error unlinking shared memory \"{}\".", logging::c_str(name_ptr)),
                    );
                    response = -1;
                }
            }
        }
        c.shm_interface_name[0] = 0; // remove the name to signify it's vacant
    }
    response
}

pub fn delete_clients(clients: &mut [ClientRecord]) -> c_int {
    let mut response = 0;
    for i in 0..MAX_CLIENTS as c_int {
        if delete_client(clients, i) != 0 {
            response = -1;
        }
    }
    response
}

pub fn find_clock_source_record(
    sender: *const c_char,
    clocks: &[ClockSourcePrivateData],
) -> c_int {
    for (i, c) in clocks.iter().enumerate() {
        if c.flags & CLOCK_IS_IN_USE != 0 && c_strcasecmp(sender, &c.ip[..]) {
            return i as c_int;
        }
    }
    -1
}

#[cfg(not(miri))]
fn resolve_numeric_host_family(sender: *const c_char) -> Option<c_int> {
    let hints = AddrInfo {
        ai_flags: AI_NUMERICHOST,
        ai_family: AF_UNSPEC,
        ai_socktype: 0,
        ai_protocol: 0,
        ai_addrlen: 0,
        ai_addr: std::ptr::null_mut(),
        ai_canonname: std::ptr::null_mut(),
        ai_next: std::ptr::null_mut(),
    };
    let mut res: *mut AddrInfo = std::ptr::null_mut();
    let ret = unsafe { getaddrinfo(sender, std::ptr::null(), std::ptr::addr_of!(hints), std::ptr::addr_of_mut!(res)) };
    if ret != 0 {
        let err = logging::c_str(unsafe { crate::nqptp_utilities::gai_strerror(ret) });
        logging::log_debug(1, format!("cannot getaddrinfo for ip: {err}."));
        return None;
    }
    let family = AddrInfoIter::new(res).next().map_or(0, |r| r.ai_family);
    unsafe { freeaddrinfo(res) };
    Some(family)
}

#[cfg(miri)]
fn resolve_numeric_host_family(sender: *const c_char) -> Option<c_int> {
    let text = String::from_utf8_lossy(c_bytes(sender));
    if text.contains(':') {
        return Some(10);
    }
    let octets: Vec<&str> = text.split('.').collect();
    if octets.len() == 4 && octets.iter().all(|o| o.parse::<u8>().is_ok()) {
        Some(2)
    } else {
        None
    }
}

pub fn create_clock_source_record(
    sender: *const c_char,
    clocks: &mut [ClockSourcePrivateData],
) -> c_int {
    let slot = clocks.iter().position(|c| c.flags & CLOCK_IS_IN_USE == 0);
    let Some(i) = slot else {
        logging::log_debug(1, "Clock tables full!".to_string());
        return -1;
    };
    let Some(family) = resolve_numeric_host_family(sender) else {
        logging::log_debug(1, format!("cannot resolve ip: \"{}\".", logging::c_str(sender)));
        return -1;
    };
    let c = &mut clocks[i];
    *c = ClockSourcePrivateData::EMPTY;
    let sender_bytes = c_bytes(sender);
    c_strncpy(&mut c.ip, sender_bytes);
    c.family = family;
    c.flags |= CLOCK_IS_IN_USE;
    logging::log_debug(
        2,
        format!(
            "create record for ip: {}, family: {}.",
            logging::c_str(c.ip.as_ptr().cast::<c_char>()),
            if family == 10 { "IPv6" } else { "IPv4" }
        ),
    );
    i as c_int
}

#[allow(clippy::too_many_arguments)]
pub fn update_master_clock_info(
    clients: &[ClientRecord],
    client_id: c_int,
    master_clock_id: u64,
    ip: *const c_char,
    local_time: u64,
    local_to_master_offset: u64,
    clock_change_offset: u64,
    mastership_start_time: u64,
) {
    // The update lands in the requesting client's own shared memory interface only.
    if client_is_in_use(clients, client_id) == 0 {
        logging::log_debug(
            1,
            format!("update_master_clock_info for unknown client id {client_id} ignored."),
        );
        return;
    }
    let sm = clients[client_id as usize].shared_memory;
    if sm.is_null() {
        return;
    }
    unsafe {
        (*sm).main.master_clock_id = master_clock_id;
        if ip.is_null() {
            (*sm).main.master_clock_start_time = 0;
            (*sm).main.local_time = 0;
            (*sm).main.local_to_master_time_offset = 0;
            (*sm).main.clock_change_offset = 0;
        } else {
            (*sm).main.master_clock_start_time = mastership_start_time;
            (*sm).main.local_time = local_time;
            (*sm).main.local_to_master_time_offset = local_to_master_offset;
            (*sm).main.clock_change_offset = clock_change_offset;
        }
        fence(Ordering::SeqCst); // __sync_synchronize()
        (*sm).secondary = (*sm).main;
        fence(Ordering::SeqCst);
    }
}

// Cross-language layout guard: the C shim/harness assert sizeof() of the C
// header structs against these exported constants (see util_harness.c).
#[unsafe(no_mangle)]
pub static aircrab_sizeof_client_record: usize = std::mem::size_of::<ClientRecord>();
#[unsafe(no_mangle)]
pub static aircrab_sizeof_clock_source_private_data: usize =
    std::mem::size_of::<ClockSourcePrivateData>();
#[unsafe(no_mangle)]
pub static aircrab_sizeof_shm_structure: usize = std::mem::size_of::<ShmStructure>();

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_get_client_name(clients: *const ClientRecord, client_id: c_int) -> *const c_char {
    if clients.is_null() {
        return c"".as_ptr();
    }
    get_client_name(unsafe { std::slice::from_raw_parts(clients, MAX_CLIENTS) }, client_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_client_is_in_use(clients: *const ClientRecord, client_id: c_int) -> c_int {
    if clients.is_null() {
        return 0;
    }
    client_is_in_use(unsafe { std::slice::from_raw_parts(clients, MAX_CLIENTS) }, client_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_get_client_id(clients: *mut ClientRecord, name: *const c_char) -> c_int {
    if clients.is_null() {
        return -1;
    }
    get_client_id(unsafe { std::slice::from_raw_parts_mut(clients, MAX_CLIENTS) }, name)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_delete_client(clients: *mut ClientRecord, client_id: c_int) -> c_int {
    if clients.is_null() {
        return -1;
    }
    delete_client(unsafe { std::slice::from_raw_parts_mut(clients, MAX_CLIENTS) }, client_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_delete_clients(clients: *mut ClientRecord) -> c_int {
    if clients.is_null() {
        return -1;
    }
    delete_clients(unsafe { std::slice::from_raw_parts_mut(clients, MAX_CLIENTS) })
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_find_clock_source_record(
    sender: *const c_char,
    clocks: *mut ClockSourcePrivateData,
) -> c_int {
    if clocks.is_null() {
        return -1;
    }
    find_clock_source_record(sender, unsafe { std::slice::from_raw_parts(clocks, MAX_CLOCKS) })
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_create_clock_source_record(
    sender: *const c_char,
    clocks: *mut ClockSourcePrivateData,
) -> c_int {
    if clocks.is_null() {
        return -1;
    }
    create_clock_source_record(sender, unsafe { std::slice::from_raw_parts_mut(clocks, MAX_CLOCKS) })
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn aircrab_update_master_clock_info(
    clients: *const ClientRecord,
    client_id: c_int,
    master_clock_id: u64,
    ip: *const c_char,
    local_time: u64,
    local_to_master_offset: u64,
    clock_change_offset: u64,
    mastership_start_time: u64,
) {
    if clients.is_null() {
        return;
    }
    update_master_clock_info(
        unsafe { std::slice::from_raw_parts(clients, MAX_CLIENTS) },
        client_id,
        master_clock_id,
        ip,
        local_time,
        local_to_master_offset,
        clock_change_offset,
        mastership_start_time,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::large_stack_arrays)]
    fn zeroed_clients() -> [ClientRecord; MAX_CLIENTS] {
        [const { ClientRecord::EMPTY }; MAX_CLIENTS]
    }

    #[test]
    fn client_lifecycle() {
        let mut clients = zeroed_clients();
        assert_eq!(client_is_in_use(&clients, 0), 0);
        assert_eq!(get_client_id(&mut clients, c"/aircrab-test-none".as_ptr()), 0);
        assert_eq!(client_is_in_use(&clients, 0), 1);
        assert_eq!(get_client_id(&mut clients, c"/aircrab-test-none".as_ptr()), 0, "same name -> same slot");
        let name = get_client_name(&clients, 0);
        assert_eq!(unsafe { CStr::from_ptr(name) }.to_bytes(), b"/aircrab-test-none");
        assert_eq!(get_client_name(&clients, 99), c"".as_ptr());
        assert_eq!(delete_client(&mut clients, 0), 0);
        assert_eq!(client_is_in_use(&clients, 0), 0);
    }

    #[test]
    fn clock_source_records() {
        let mut clocks = [const { ClockSourcePrivateData::EMPTY }; MAX_CLOCKS];
        assert_eq!(find_clock_source_record(c"10.0.0.1".as_ptr(), &clocks), -1);
        assert_eq!(create_clock_source_record(c"10.0.0.1".as_ptr(), &mut clocks), 0);
        assert_eq!(find_clock_source_record(c"10.0.0.1".as_ptr(), &clocks), 0);
        assert_eq!(find_clock_source_record(c"10.0.0.2".as_ptr(), &clocks), -1);
        assert_eq!(create_clock_source_record(c"10.0.0.2".as_ptr(), &mut clocks), 1);
        assert_eq!(clocks[0].family, 2, "IPv4 family");
        assert!(clocks[0].flags & CLOCK_IS_IN_USE != 0);
        assert_eq!(create_clock_source_record(c"not-an-ip".as_ptr(), &mut clocks), -1);
    }

    #[test]
    fn update_master_clock_info_writes_both_records() {
        let mut clients = zeroed_clients();
        assert_eq!(get_client_id(&mut clients, c"/aircrab-test-mc".as_ptr()), 0);
        let sm = clients[0].shared_memory;
        assert!(!sm.is_null());
        update_master_clock_info(&clients, 0, 0x1234, c"10.0.0.9".as_ptr(), 100, 200, 300, 400);
        unsafe {
            assert_eq!((*sm).main.master_clock_id, 0x1234);
            assert_eq!((*sm).main.local_time, 100);
            assert_eq!((*sm).main.local_to_master_time_offset, 200);
            assert_eq!((*sm).main.clock_change_offset, 300);
            assert_eq!((*sm).main.master_clock_start_time, 400);
            assert_eq!((*sm).secondary.master_clock_id, 0x1234, "secondary mirrors main");
            assert_eq!((*sm).version, NQPTP_SHM_STRUCTURES_VERSION);
        }
        update_master_clock_info(&clients, 0, 0, std::ptr::null(), 0, 0, 0, 0);
        unsafe {
            assert_eq!((*sm).main.master_clock_id, 0);
            assert_eq!((*sm).main.local_time, 0);
            assert_eq!((*sm).secondary.local_time, 0);
        }
        update_master_clock_info(&clients, 5, 1, std::ptr::null(), 0, 0, 0, 0); // unknown client: ignored
        assert_eq!(delete_client(&mut clients, 0), 0);
    }
}
