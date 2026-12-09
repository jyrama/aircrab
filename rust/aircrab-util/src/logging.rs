//! Shared logging for the aircrab Rust seams (both binaries), backed by
//! tracing-subscriber. The C debug.c log format is deliberately NOT preserved.
//! The debug.h symbols (`debug_init`,
//! `debug_level`, `get_absolute_time_in_ns`, `_die`/`_warn`/`_inform`/`_debug`)
//! are defined here directly as C-variadic extern "C" functions (stable since
//! Rust 1.99): the `VaList` is forwarded to `vsnprintf` for formatting, then the
//! message goes out through tracing. Once call sites are native Rust they
//! can use the tracing macros directly.

use std::ffi::{CStr, VaList, c_char, c_int};
use std::sync::Once;
use std::sync::atomic::{AtomicI32, Ordering};

use tracing::{debug, error, info, warn};

unsafe extern "C" {
    fn vsnprintf(s: *mut c_char, n: usize, format: *const c_char, ap: VaList<'_>) -> c_int;
}

static DEBUG_LEVEL: AtomicI32 = AtomicI32::new(0);
static SUBSCRIBER: Once = Once::new();

fn install_subscriber() {
    SUBSCRIBER.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .try_init();
    });
}

pub fn c_str(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

/// C semantics: a debug message at `level` is visible when level <= debuglev.
const fn debug_visible(level: i32, debuglev: i32) -> bool {
    level <= debuglev
}

/// Format a C printf-style message; the `VaList` is ABI-compatible with C `va_list`.
unsafe fn format_message(format: *const c_char, args: VaList<'_>) -> String {
    let mut buf = [0u8; 1024];
    if format.is_null() {
        return String::new();
    }
    let n = unsafe { vsnprintf(buf.as_mut_ptr().cast::<c_char>(), buf.len(), format, args) };
    let end = buf
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(buf.len())
        .min(if n >= 0 { n.cast_unsigned() as usize } else { buf.len() });
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn emit(kind: u8, filename: *const c_char, linenumber: c_int, level: c_int, text: String) {
    // Lazy install: a C tree that keeps its own debug_init must not leave us
    // without a subscriber.
    install_subscriber();
    let debuglev = DEBUG_LEVEL.load(Ordering::SeqCst);
    if kind == 3 && !debug_visible(level, debuglev) {
        return;
    }
    let file = c_str(filename);
    let text = if file.is_empty() {
        text
    } else {
        format!("{file}:{linenumber} {text}")
    };
    match kind {
        0 => {
            error!("fatal error: {text}");
            std::process::exit(1);
        }
        1 => warn!("warning: {text}"),
        2 => info!("{text}"),
        _ => debug!("{text}"),
    }
}

/// Native-Rust call sites: gated debug emit (visible when level <= debuglev).
pub fn log_debug(level: c_int, text: String) {
    emit(3, std::ptr::null(), 0, level, text);
}

/// Native-Rust call sites: fatal error, exits(1) like the C `die()`.
pub fn die(text: String) -> ! {
    emit(0, std::ptr::null(), 0, 0, text);
    unreachable!()
}

#[unsafe(no_mangle)]
pub extern "C" fn debug_init(
    level: c_int,
    _show_elapsed_time: c_int,
    _show_relative_time: c_int,
    _show_file_and_line: c_int,
) {
    install_subscriber();
    DEBUG_LEVEL.store(level, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn debug_level() -> c_int {
    DEBUG_LEVEL.load(Ordering::SeqCst)
}

/// For C trees that keep their own `debug_init`/level setters: keep the lib's
/// debug-level gating in sync.
#[unsafe(no_mangle)]
pub extern "C" fn aircrab_set_debug_level(level: c_int) {
    DEBUG_LEVEL.store(level, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn get_absolute_time_in_ns() -> u64 {
    #[cfg(miri)]
    {
        return 1_800_000_000_000_000_000;
    }
    #[cfg(not(miri))]
    {
        let tn = rustix::time::clock_gettime(rustix::time::ClockId::Realtime);
        tn.tv_sec
            .cast_unsigned()
            .wrapping_mul(1_000_000_000)
            .wrapping_add(tn.tv_nsec.cast_unsigned())
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _die(filename: *const c_char, linenumber: c_int, format: *const c_char, args: ...) {
    let text = unsafe { format_message(format, args) };
    emit(0, filename, linenumber, 0, text);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _warn(filename: *const c_char, linenumber: c_int, format: *const c_char, args: ...) {
    let text = unsafe { format_message(format, args) };
    emit(1, filename, linenumber, 0, text);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _inform(filename: *const c_char, linenumber: c_int, format: *const c_char, args: ...) {
    let text = unsafe { format_message(format, args) };
    emit(2, filename, linenumber, 0, text);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _debug(filename: *const c_char, linenumber: c_int, level: c_int, format: *const c_char, args: ...) {
    let text = unsafe { format_message(format, args) };
    emit(3, filename, linenumber, level, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_visibility_matches_c() {
        assert!(debug_visible(1, 2));
        assert!(debug_visible(2, 2));
        assert!(!debug_visible(3, 2));
        assert!(!debug_visible(1, 0));
    }

    #[test]
    fn debug_level_roundtrip() {
        let _g = crate::DEBUG_LEVEL_TEST_LOCK.lock().unwrap();
        debug_init(3, 0, 0, 1);
        assert_eq!(debug_level(), 3);
        debug_init(0, 0, 0, 1);
        assert_eq!(debug_level(), 0);
    }

    #[test]
    fn absolute_time_is_realtime_and_sane() {
        let t = get_absolute_time_in_ns();
        // CLOCK_REALTIME: well past 2020-01-01 in ns
        assert!(t > 1_577_836_800_000_000_000);
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    #[allow(clippy::used_underscore_items)]
    fn variadic_format_and_emit_do_not_panic() {
        let _g = crate::DEBUG_LEVEL_TEST_LOCK.lock().unwrap();
        debug_init(2, 0, 0, 1);
        unsafe {
            _inform(c"logging.rs".as_ptr(), 1, c"hello %d %s".as_ptr(), 42, c"world".as_ptr());
            _debug(c"logging.rs".as_ptr(), 2, 1, c"dbg %x".as_ptr(), 255);
            _debug(c"logging.rs".as_ptr(), 3, 5, c"hidden %d".as_ptr(), 1); // level 5 > 2: filtered
            _warn(c"logging.rs".as_ptr(), 4, c"warn %.2f".as_ptr(), std::f64::consts::PI);
        }
    }
}
