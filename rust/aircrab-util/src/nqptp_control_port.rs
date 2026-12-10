//! Port of `handle_control_port_messages()` from nqptp/nqptp-message-handlers.c
//! behind an extern "C" seam. The `clients[]` array stays a C global and is
//! passed in, as in `nqptp_clock_sources.rs`.

use std::ffi::{CStr, c_char, c_int};

use crate::nqptp_clock_sources::{
    ClientRecord, ClockSourcePrivateData, MAX_CLIENTS, MAX_CLOCKS, create_clock_source_record,
    find_clock_source_record, get_client_id, get_client_name, update_master_clock_info,
};

// Cursor over the remainder of the in-place buffer; None matches a NULL
// stringp in C strsep.
type Rest = Option<(*mut u8, usize)>;

// C strsep(&p, " "): returns the token pointer and advances the cursor past the
// delimiter.
fn strsep(rest: &mut Rest, delim: u8) -> Option<*mut c_char> {
    let (ptr, len) = (*rest)?;
    let mut i = 0;
    while i < len {
        let b = unsafe { *ptr.add(i) };
        if b == delim || b == 0 {
            break;
        }
        i += 1;
    }
    let token = ptr.cast::<c_char>();
    if i < len && unsafe { *ptr.add(i) } == delim {
        unsafe { *ptr.add(i) = 0 };
        *rest = Some((unsafe { ptr.add(i + 1) }, len - i - 1));
    } else {
        *rest = None;
    }
    Some(token)
}

fn token_eq(token: *mut c_char, lit: &CStr) -> bool {
    if token.is_null() {
        return false;
    }
    unsafe { CStr::from_ptr(token) }.to_bytes() == lit.to_bytes()
}

fn token_str(token: *const c_char) -> String {
    if token.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(token).to_string_lossy().into_owned() }
}

const fn clear_clocks(client: &mut ClientRecord) {
    client.clocks_private = [const { ClockSourcePrivateData::EMPTY }; MAX_CLOCKS];
}

fn handle_play(client: &mut ClientRecord, reception_time: u64) {
    tracing::debug!("Play.");
    let mut will_ask_for_a_reset = 0;
    if client.clock_is_active != 0 {
        tracing::debug!("clock is already active");
    } else if client.clock_validity_expiration_time == 0 {
        tracing::debug!("no clock_validity_expiration_time.");
        will_ask_for_a_reset = 1;
    } else {
        let expiration = i64::try_from(client.clock_validity_expiration_time).unwrap_or(i64::MAX);
        let now = i64::try_from(reception_time).unwrap_or(i64::MAX);
        if expiration.wrapping_sub(now) < 0 {
            tracing::debug!("Clock validity may have expired, so ask for a reset.");
            will_ask_for_a_reset = 1;
        }
    }
    if will_ask_for_a_reset != 0 {
        tracing::debug!("Reset clock smoothing");
        client.reset_clock_smoothing = 1;
    }
    client.clock_is_active = 1;
    client.clock_validity_expiration_time = 0;
}

fn handle_stop(client: &mut ClientRecord, reception_time: u64) {
    tracing::debug!("Stop");
    if client.clock_is_active != 0 {
        tracing::debug!("reset clock_validity_expiration_time to 2.25 seconds in the future.");
        client.clock_validity_expiration_time = reception_time + 2_250_000_000;
        client.clock_is_active = 0;
    } else {
        tracing::debug!("clock is already inactive.");
    }
}

fn handle_stop_timing(clients: &mut [ClientRecord], idx: usize, client_id: c_int) {
    let name = token_str(get_client_name(clients, client_id));
    tracing::debug!("Stop Timing for client \"{name}\".");
    let client = &mut clients[idx];
    client.clock_is_active = 0;
    tracing::debug!("Clear timing peer group.");
    clear_clocks(client);
    update_master_clock_info(clients, client_id, 0, std::ptr::null(), 0, 0, 0, 0);
}

fn handle_start_timing(
    rest: &mut Rest,
    command: *mut c_char,
    clients: &mut [ClientRecord],
    idx: usize,
    client_id: c_int,
    reception_time: u64,
) {
    let name = token_str(get_client_name(clients, client_id));
    tracing::debug!("Start Timing for client \"{name}\".");
    clear_clocks(&mut clients[idx]);
    if token_eq(command, c"T") {
        for c in &mut clients[idx].clocks_private {
            c.announcements_without_followups = 0;
            c.follow_up_number = 0;
        }
        if let Some(new_ip) = strsep(rest, b' ')
            && unsafe { *new_ip != 0 }
        {
            let clocks = &mut clients[idx].clocks_private;
            let mut t = find_clock_source_record(new_ip, clocks);
            if t == -1 {
                t = create_clock_source_record(new_ip, clocks);
            }
            if t != -1 {
                tracing::debug!("Monitor clock at {}.", token_str(new_ip));
            }
        }
        tracing::debug!("reset clock_validity_expiration_time to 5.0 seconds in the future.");
        clients[idx].clock_validity_expiration_time = reception_time + 5_000_000_000;
    } else {
        tracing::warn!("Unrecognised string on the control port.");
    }
}

pub fn handle_control_port_messages(
    buf: &mut [u8],
    recv_len: isize,
    reception_time: u64,
    clients: &mut [ClientRecord],
) {
    if recv_len == -1 {
        tracing::warn!("Bad packet on the control port.");
        return;
    }
    let Ok(n) = usize::try_from(recv_len) else {
        tracing::warn!("Missing or empty packet on the control port.");
        return;
    };
    if n == 0 || n > buf.len() {
        return;
    }
    buf[n - 1] = 0;
    let msg_ptr = buf.as_ptr().cast::<c_char>();
    let mut rest: Rest = Some((buf.as_mut_ptr(), n));

    tracing::debug!("New control port message: \"{}\".", token_str(msg_ptr));
    let Some(smi_name) = strsep(&mut rest, b' ') else {
        tracing::warn!("SMI Interface Name not found on the control port.");
        return;
    };
    let client_id = get_client_id(clients, smi_name);
    if client_id == -1 {
        tracing::warn!(
            "Could not find or create a record for SMI Interface \"{}\".",
            token_str(smi_name)
        );
        return;
    }
    let Some(command) = strsep(&mut rest, b' ') else {
        return;
    };
    let rest_is_none = rest.is_none();
    let idx = usize::try_from(client_id).expect("client_id is non-negative");

    if token_eq(command, c"B") && rest_is_none {
        handle_play(&mut clients[idx], reception_time);
    } else if token_eq(command, c"E") && rest_is_none {
        handle_stop(&mut clients[idx], reception_time);
    } else if token_eq(command, c"P") && rest_is_none {
        tracing::debug!("Pause");
    } else if token_eq(command, c"T") && rest_is_none {
        handle_stop_timing(clients, idx, client_id);
    } else {
        handle_start_timing(&mut rest, command, clients, idx, client_id, reception_time);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_handle_control_port_messages(
    buf: *mut c_char,
    recv_len: isize,
    reception_time: u64,
    clients: *mut ClientRecord,
) {
    if buf.is_null() || clients.is_null() {
        return;
    }
    let len = usize::try_from(recv_len).unwrap_or(0);
    unsafe {
        handle_control_port_messages(
            std::slice::from_raw_parts_mut(buf.cast::<u8>(), len),
            recv_len,
            reception_time,
            std::slice::from_raw_parts_mut(clients, MAX_CLIENTS),
        );
    }
}
