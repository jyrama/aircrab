//! Shared logging for the aircrab Rust seams (both binaries), backed by
//! tracing-subscriber. The C debug.c log format is deliberately NOT preserved.
//! The debug.h symbols (`debug_init`,
//! `debug_level`, `get_absolute_time_in_ns`, `_die`/`_warn`/`_inform`/`_debug`)
//! are defined here directly as C-variadic extern "C" functions (stable since
//! Rust 1.99): the `VaList` is forwarded to `vsnprintf` for formatting, then the
//! message goes out through tracing. Once call sites are native Rust they
//! can use the tracing macros directly.
//!
//! Log output is configurable at runtime via two atomics:
//! - `LOG_FORMAT` selects a format preset (full / journald / syslog / compact / debug)
//! - `LOG_OUTPUT` selects the backend (stderr via fmt layer, or journald via
//!   tracing-journald). The backend is fixed at subscriber-install time (first
//!   emit); the format preset is read on every event and can change live.
//!
//! On the journald backend, the C source location is passed as structured
//! fields (`code_file`/`code_line`) rather than being prepended to the
//! message text, and `LOG_FORMAT` is ignored.

use std::ffi::{CStr, VaList, c_char, c_int};
use std::fmt;
use std::sync::Once;
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};

use tracing::{debug, error, info, warn};
use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::prelude::*;
use tracing_subscriber::registry::LookupSpan;

unsafe extern "C" {
    fn vsnprintf(s: *mut c_char, n: usize, format: *const c_char, ap: VaList<'_>) -> c_int;
}

static DEBUG_LEVEL: AtomicI32 = AtomicI32::new(0);
static SUBSCRIBER: Once = Once::new();

// Log format presets (LOG_FORMAT).
const FORMAT_FULL: usize = 0; // TIMESTAMP LEVEL target: file:line msg
const FORMAT_JOURNALD: usize = 1; // msg only (journald adds ts/host/pid)
const FORMAT_SYSLOG: usize = 2; // LEVEL: msg
const FORMAT_COMPACT: usize = 3; // LEVEL file:line: msg
const FORMAT_DEBUG: usize = 4; // ELAPSED RELATIVE file:line LEVEL: msg

// Log output backends (LOG_OUTPUT). Fixed at subscriber-install time.
const OUTPUT_STDERR: usize = 0;
const OUTPUT_JOURNALD: usize = 1;

static LOG_FORMAT: AtomicUsize = AtomicUsize::new(FORMAT_FULL);
static LOG_OUTPUT: AtomicUsize = AtomicUsize::new(OUTPUT_STDERR);
// What was actually installed. `emit()` branches on this, not on LOG_OUTPUT.
// With fail-fast journald, the only way ACTIVE_BACKEND stays OUTPUT_STDERR
// after --log-systemd is if try_init() failed because another subscriber was
// already installed (shouldn't happen with the Once guard, but defensive).
static ACTIVE_BACKEND: AtomicUsize = AtomicUsize::new(OUTPUT_STDERR);

// Timing state for the `debug` format preset.
static NS_TIME_AT_STARTUP: AtomicU64 = AtomicU64::new(0);
static NS_TIME_AT_LAST_MESSAGE: AtomicU64 = AtomicU64::new(0);

fn install_subscriber() {
    SUBSCRIBER.call_once(|| {
        let output = LOG_OUTPUT.load(Ordering::SeqCst);
        if output == OUTPUT_JOURNALD {
            // aircrab_set_log_systemd() already verified journald is available
            // and would have exited if not. Re-check here in case the socket
            // disappeared between then and now -- either way, fail fast rather
            // than silently degrading to stderr.
            match tracing_journald::Layer::new() {
                Ok(layer) => {
                    // No prefix on custom fields: code_file/code_line from the
                    // C callsite map directly to journald CODE_FILE/CODE_LINE.
                    let layer = layer.with_field_prefix(None);
                    if tracing_subscriber::registry().with(layer).try_init().is_ok() {
                        ACTIVE_BACKEND.store(OUTPUT_JOURNALD, Ordering::SeqCst);
                    }
                }
                Err(e) => {
                    eprintln!("fatal: --log-systemd requested but journald is unavailable: {e}");
                    std::process::exit(1);
                }
            }
        } else {
            let _ = tracing_subscriber::fmt()
                .with_writer(std::io::stderr)
                .with_ansi(false)
                .with_max_level(tracing::Level::TRACE)
                .event_format(AircrabFormat)
                .try_init();
        }
    });
}

/// Explicitly install the logging subscriber with the configured backend.
/// Call this once after argument parsing and before any log output, so the
/// backend is determined by CLI/config settings rather than by whichever
/// code path happens to emit the first message.
///
/// If not called explicitly, the subscriber is installed lazily on the first
/// message that passes the debug-level filter (see `emit()`).
#[unsafe(no_mangle)]
pub extern "C" fn aircrab_init_logging() {
    install_subscriber();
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

/// Map the C `kind` byte to a level label for the presets that print one.
const fn kind_level_label(kind: u8) -> &'static str {
    match kind {
        0 => "ERROR",
        1 => "WARN",
        2 => "INFO",
        _ => "DEBUG",
    }
}

fn emit(kind: u8, filename: *const c_char, linenumber: c_int, level: c_int, text: String) {
    // Filter BEFORE installing the subscriber: a filtered-out debug message
    // early in startup (e.g. shairport-sync's debug(1, ...) before
    // parse_options) must not trigger subscriber installation with the
    // default stderr backend, because --log-systemd is processed later.
    let debuglev = DEBUG_LEVEL.load(Ordering::SeqCst);
    if kind == 3 && !debug_visible(level, debuglev) {
        return;
    }
    // Lazy install on the first message that actually passes the filter.
    install_subscriber();
    let file = c_str(filename);

    // Journald backend: structured logging. The C source location goes as
    // separate tracing fields (code_file/code_line -> journald CODE_FILE/
    // CODE_LINE via the field-prefix-less layer), not baked into the message.
    if ACTIVE_BACKEND.load(Ordering::SeqCst) == OUTPUT_JOURNALD {
        if file.is_empty() {
            match kind {
                0 => {
                    error!("fatal error: {text}");
                    std::process::exit(1);
                }
                1 => warn!("{text}"),
                2 => info!("{text}"),
                _ => debug!("{text}"),
            }
        } else {
            match kind {
                0 => {
                    error!(code_file = %file, code_line = linenumber, "fatal error: {text}");
                    std::process::exit(1);
                }
                1 => warn!(code_file = %file, code_line = linenumber, "{text}"),
                2 => info!(code_file = %file, code_line = linenumber, "{text}"),
                _ => debug!(code_file = %file, code_line = linenumber, "{text}"),
            }
        }
        return;
    }

    // Stderr backend: text prefix based on the format preset. The C-side
    // prefix (file:line and, for `debug`, the level label) is constructed
    // here because the C source location is not visible to the tracing
    // subscriber -- it only sees logging.rs as the callsite.
    let format = LOG_FORMAT.load(Ordering::SeqCst);
    let text = match format {
        FORMAT_JOURNALD | FORMAT_SYSLOG => text,
        FORMAT_COMPACT => {
            if file.is_empty() {
                text
            } else {
                format!("{file}:{linenumber}: {text}")
            }
        }
        FORMAT_DEBUG => {
            let label = kind_level_label(kind);
            if file.is_empty() {
                format!("{label}: {text}")
            } else {
                format!("{file}:{linenumber} {label}: {text}")
            }
        }
        _ => {
            // FORMAT_FULL
            if file.is_empty() {
                text
            } else {
                format!("{file}:{linenumber} {text}")
            }
        }
    };

    match kind {
        0 => {
            error!("fatal error: {text}");
            std::process::exit(1);
        }
        1 => warn!("{text}"),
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
    let now = get_absolute_time_in_ns();
    NS_TIME_AT_STARTUP.store(now, Ordering::SeqCst);
    NS_TIME_AT_LAST_MESSAGE.store(now, Ordering::SeqCst);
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

/// Set the log format preset from a C string. Accepted values:
/// "full", "journald", "syslog", "compact", "debug".
/// Returns 0 on success, -1 on unknown value.
///
/// # Safety
/// `name` must be a valid null-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_set_log_format(name: *const c_char) -> c_int {
    let s = c_str(name);
    let fmt = match s.as_str() {
        "full" => FORMAT_FULL,
        "journald" => FORMAT_JOURNALD,
        "syslog" => FORMAT_SYSLOG,
        "compact" => FORMAT_COMPACT,
        "debug" => FORMAT_DEBUG,
        _ => return -1,
    };
    LOG_FORMAT.store(fmt, Ordering::SeqCst);
    0
}

/// Select the journald output backend (tracing-journald Layer instead of the
/// stderr fmt layer). Must be called before the first log emit; the backend
/// is fixed when the subscriber is installed.
///
/// Fail-fast: if journald is not available (e.g. not running under systemd),
/// print an error to stderr and exit(1) immediately. Silently falling back to
/// stderr would mask a misconfiguration.
///
/// When active, `emit()` passes the C source location as structured tracing
/// fields (`code_file`/`code_line` -> journald `CODE_FILE`/`CODE_LINE`)
/// instead of prepending them to the message text. The `LOG_FORMAT` preset
/// is ignored on this backend -- journald entries are always structured.
#[unsafe(no_mangle)]
pub extern "C" fn aircrab_set_log_systemd() {
    if let Err(e) = tracing_journald::Layer::new() {
        eprintln!("fatal: --log-systemd requested but journald is unavailable: {e}");
        eprintln!("hint: is this process running under systemd? Check that the");
        eprintln!("      journald socket exists at /run/systemd/journal/socket.");
        std::process::exit(1);
    }
    LOG_OUTPUT.store(OUTPUT_JOURNALD, Ordering::SeqCst);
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

/// Collects the formatted message out of a tracing event's fields.
#[derive(Default)]
struct MessageVisitor(String);

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

/// Custom `FormatEvent` that renders the tracing-side prefix according to the
/// active `LOG_FORMAT` preset. The C-side prefix (`file:line`) is already part
/// of the message string, constructed in `emit()`.
struct AircrabFormat;

impl<S, N> FormatEvent<S, N> for AircrabFormat
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: tracing_subscriber::fmt::format::Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> fmt::Result {
        let format = LOG_FORMAT.load(Ordering::SeqCst);
        let meta = event.metadata();
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let message = &visitor.0;

        match format {
            FORMAT_JOURNALD => {
                writeln!(writer, "{message}")
            }
            FORMAT_SYSLOG => {
                writeln!(writer, "{}: {}", meta.level(), message)
            }
            FORMAT_COMPACT => {
                writeln!(writer, "{} {}", meta.level(), message)
            }
            FORMAT_DEBUG => {
                let now = get_absolute_time_in_ns();
                let startup = NS_TIME_AT_STARTUP.load(Ordering::SeqCst);
                let last = NS_TIME_AT_LAST_MESSAGE.swap(now, Ordering::SeqCst);
                // Same u64->f64 cast as the C original (1.0 * ns / 1e9); the
                // precision loss is acceptable for human-readable timings.
                #[allow(clippy::cast_precision_loss)]
                let elapsed = now.wrapping_sub(startup) as f64 / 1e9;
                #[allow(clippy::cast_precision_loss)]
                let relative = now.wrapping_sub(last) as f64 / 1e9;
                writeln!(writer, "{elapsed:20.9} {relative:20.9} {message}")
            }
            _ => {
                // FORMAT_FULL: RFC3339 timestamp, level, target -- same shape
                // as tracing-subscriber's default.
                use tracing_subscriber::fmt::time::SystemTime;
                SystemTime.format_time(&mut writer)?;
                writeln!(writer, " {} {}: {}", meta.level(), meta.target(), message)
            }
        }
    }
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
    fn log_format_accepts_known_presets() {
        unsafe {
            assert_eq!(aircrab_set_log_format(c"full".as_ptr()), 0);
            assert_eq!(LOG_FORMAT.load(Ordering::SeqCst), FORMAT_FULL);
            assert_eq!(aircrab_set_log_format(c"journald".as_ptr()), 0);
            assert_eq!(LOG_FORMAT.load(Ordering::SeqCst), FORMAT_JOURNALD);
            assert_eq!(aircrab_set_log_format(c"syslog".as_ptr()), 0);
            assert_eq!(LOG_FORMAT.load(Ordering::SeqCst), FORMAT_SYSLOG);
            assert_eq!(aircrab_set_log_format(c"compact".as_ptr()), 0);
            assert_eq!(LOG_FORMAT.load(Ordering::SeqCst), FORMAT_COMPACT);
            assert_eq!(aircrab_set_log_format(c"debug".as_ptr()), 0);
            assert_eq!(LOG_FORMAT.load(Ordering::SeqCst), FORMAT_DEBUG);
            assert_eq!(aircrab_set_log_format(c"bogus".as_ptr()), -1);
        }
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
