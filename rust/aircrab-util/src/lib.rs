//! Shared utilities for the aircrab Rust seams (both C trees): byte-order
//! helpers, time helpers and `shm_ftruncate` ported from nqptp/general-utilities.c,
//! plus tracing-subscriber logging. Safe Rust API plus an extern "C" seam
//! (`aircrab_*` symbols) so the C trees can call in without symbol collisions.

pub(crate) mod logging;
pub(crate) mod nqptp_clock_sources;
pub(crate) mod nqptp_utilities;

use std::os::raw::{c_int, c_long};

/// Serializes tests that mutate the global debug level.
#[cfg(test)]
pub(crate) static DEBUG_LEVEL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Write `num` as 8 big-endian bytes into `out` (C: hcton64).
pub fn hcton64(num: u64, out: &mut [u8]) {
    out[..8].copy_from_slice(&num.to_be_bytes());
}

/// Read 8 big-endian bytes (C: nctoh64).
#[must_use]
pub fn nctoh64(p: &[u8]) -> u64 {
    u64::from_be_bytes(p[..8].try_into().unwrap_or([0; 8]))
}

/// Read 4 big-endian bytes (C: nctohl).
#[must_use]
pub fn nctohl(p: &[u8]) -> u32 {
    u32::from_be_bytes(p[..4].try_into().unwrap_or([0; 4]))
}

/// Read 2 big-endian bytes (C: nctohs).
#[must_use]
pub fn nctohs(p: &[u8]) -> u16 {
    u16::from_be_bytes(p[..2].try_into().unwrap_or([0; 2]))
}

/// Host-order u64 to network order, matching the C ntoh64 semantics.
///
/// On little-endian hosts ntohl swaps each 32-bit half, giving a full byte
/// swap; on big-endian hosts it is a 32-bit half swap.
#[must_use]
pub const fn ntoh64(n: u64) -> u64 {
    if cfg!(target_endian = "little") {
        n.swap_bytes()
    } else {
        n.rotate_left(32)
    }
}

/// timespec to nanoseconds.
///
/// Copied verbatim from the C original, including its signed-to-unsigned
/// casts and wrapping multiply: the original timers are not trusted (they
/// misbehave in production), but the port matches them exactly for now -- the
/// differential harness (`nqptp/harness/util_harness.c`) proves equivalence.
/// Revisit when these helpers get replaced.
#[must_use]
pub const fn timespec_to_ns(sec: i64, nsec: i64) -> u64 {
    sec.cast_unsigned()
        .wrapping_mul(1_000_000_000)
        .wrapping_add(nsec.cast_unsigned())
}

/// `CLOCK_MONOTONIC_RAW` time in nanoseconds (C: `get_time_now`).
///
/// Same caveat as `timespec_to_ns`: verbatim copy of the distrusted original
/// timer path, kept for equivalence.
#[must_use]
pub fn get_time_now() -> u64 {
    #[cfg(miri)]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static FAKE_MONOTONIC_NS: AtomicU64 = AtomicU64::new(60_000_000_000);
        return FAKE_MONOTONIC_NS.fetch_add(1_000_000_000, Ordering::Relaxed);
    }
    #[cfg(not(miri))]
    {
        let tn = rustix::time::clock_gettime(rustix::time::ClockId::MonotonicRaw);
        timespec_to_ns(tn.tv_sec, tn.tv_nsec)
    }
}

/// Like `ftruncate()`, but a no-op when the `fd` already refers to a file at
/// least `length` bytes (C: `shm_ftruncate`). Does not close `fd`.
#[must_use]
pub fn shm_ftruncate(fd: c_int, length: c_long) -> c_int {
    use std::os::fd::{BorrowedFd, FromRawFd};
    let ftruncate = |raw_fd: c_int| -> c_int {
        if raw_fd < 0 {
            return -1;
        }
        let borrowed = unsafe { BorrowedFd::borrow_raw(raw_fd) };
        match rustix::fs::ftruncate(borrowed, length.cast_unsigned()) {
            Ok(()) => 0,
            Err(_) => -1,
        }
    };
    if fd < 0 {
        return ftruncate(fd);
    }
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    let result = match file.metadata() {
        Ok(md) if i128::from(md.len()) >= i128::from(length) => 0,
        _ => ftruncate(fd),
    };
    std::mem::forget(file);
    result
}

/// # Safety
/// `p` must point to at least 8 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_hcton64(num: u64, p: *mut u8) {
    if p.is_null() {
        return;
    }
    let out = unsafe { std::slice::from_raw_parts_mut(p, 8) };
    hcton64(num, out);
}

/// # Safety
/// `p` must point to at least 8 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_nctoh64(p: *const u8) -> u64 {
    if p.is_null() {
        return 0;
    }
    let s = unsafe { std::slice::from_raw_parts(p, 8) };
    nctoh64(s)
}

/// # Safety
/// `p` must point to at least 4 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_nctohl(p: *const u8) -> u32 {
    if p.is_null() {
        return 0;
    }
    let s = unsafe { std::slice::from_raw_parts(p, 4) };
    nctohl(s)
}

/// # Safety
/// `p` must point to at least 2 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_nctohs(p: *const u8) -> u16 {
    if p.is_null() {
        return 0;
    }
    let s = unsafe { std::slice::from_raw_parts(p, 2) };
    nctohs(s)
}

#[unsafe(no_mangle)]
pub const extern "C" fn aircrab_ntoh64(n: u64) -> u64 {
    ntoh64(n)
}

#[unsafe(no_mangle)]
pub const extern "C" fn aircrab_timespec_to_ns(sec: i64, nsec: i64) -> u64 {
    timespec_to_ns(sec, nsec)
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_get_time_now() -> u64 {
    get_time_now()
}

#[unsafe(no_mangle)]
pub extern "C" fn aircrab_shm_ftruncate(fd: c_int, length: c_long) -> c_int {
    shm_ftruncate(fd, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hcton64_known_vector() {
        let mut buf = [0u8; 8];
        hcton64(0x0123_4567_89AB_CDEF, &mut buf);
        assert_eq!(buf, [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF]);
    }

    #[test]
    fn byte_order_edge_values() {
        for &v in &[
            0u64,
            1,
            0xFF,
            0xFFFF,
            0xFFFF_FFFF,
            0x0001_0000_0000,
            0xFFFF_FFFF_0000_0000,
            0x0000_0000_FFFF_FFFF,
            0xDEAD_BEEF_CAFE_BABE,
            u64::MAX,
        ] {
            let mut buf = [0u8; 8];
            hcton64(v, &mut buf);
            assert_eq!(buf, v.to_be_bytes(), "hcton64 wire bytes for {v:#x}");
            assert_eq!(nctoh64(&buf), v, "nctoh64 round-trip for {v:#x}");
            assert_eq!(ntoh64(v), v.swap_bytes(), "ntoh64 on LE host for {v:#x}");
        }
    }

    #[test]
    fn nctohl_nctohs_vectors() {
        assert_eq!(nctohl(b"ABCD"), 0x4142_4344);
        assert_eq!(nctohl(&[0, 0, 0, 0]), 0);
        assert_eq!(nctohl(&[0xFF; 4]), 0xFFFF_FFFF);
        assert_eq!(nctohs(b"AB"), 0x4142);
        assert_eq!(nctohs(&[0xFF; 2]), 0xFFFF);
    }

    #[test]
    fn timespec_to_ns_cases() {
        assert_eq!(timespec_to_ns(0, 0), 0);
        assert_eq!(timespec_to_ns(1, 0), 1_000_000_000);
        assert_eq!(timespec_to_ns(0, 1), 1);
        assert_eq!(
            timespec_to_ns(123_456_789, 987_654_321),
            123_456_789_987_654_321
        );
        // negative tv_sec wraps exactly like the C unsigned arithmetic
        assert_eq!(
            timespec_to_ns(-1, 0),
            (u64::MAX).wrapping_mul(1_000_000_000)
        );
    }

    #[test]
    fn get_time_now_is_monotonic_and_sane() {
        let t1 = get_time_now();
        let t2 = get_time_now();
        assert!(t1 > 0);
        assert!(t2 >= t1, "CLOCK_MONOTONIC_RAW must not go backwards");
        // within a day of uptime, i.e. a plausible monotonic clock reading
        assert!(t1 < 365 * 24 * 3600 * 1_000_000_000);
    }

    #[test]
    #[cfg_attr(miri, ignore)]
    fn shm_ftruncate_grows_and_tolerates_large_files() {
        use std::os::fd::AsRawFd;
        let dir = std::env::temp_dir();
        let path = dir.join(format!("aircrab-test-{}-grow", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        let raw_fd = file.as_raw_fd();
        // empty file, request 4096 -> grows
        assert_eq!(shm_ftruncate(raw_fd, 4096), 0);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 4096);
        // already large enough -> returns 0, size unchanged
        assert_eq!(shm_ftruncate(raw_fd, 1024), 0);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 4096);
        drop(file);
        std::fs::remove_file(&path).ok();
        // bad fd -> ftruncate fails -> -1
        assert_eq!(shm_ftruncate(-1, 4096), -1);
    }
}
