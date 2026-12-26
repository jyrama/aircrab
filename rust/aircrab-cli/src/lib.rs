use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_int};

use clap::{ArgAction, Parser};

#[derive(Parser, Debug)]
#[command(
    name = "shairport-sync",
    version,
    about = "aircrab: AirPlay 1/2 audio server (Rust clap CLI)"
)]
struct Cli {
    /// Configuration file
    #[arg(short = 'c', long = "configfile", value_name = "FILE")]
    configfile: Option<String>,
    /// Port to listen on
    #[arg(short = 'p', long = "port", value_name = "N")]
    port: Option<i32>,
    /// Service name advertised via mDNS
    #[arg(short = 'a', long = "name", value_name = "NAME")]
    name: Option<String>,
    /// Output backend
    #[arg(short = 'o', long = "output", value_name = "BACKEND")]
    output: Option<String>,
    /// Increase debug verbosity (repeatable)
    #[arg(short = 'v', long = "verbose", action = ArgAction::Count)]
    verbose: u8,
    /// Display the configuration
    #[arg(short = 'X', long = "displayConfig", action = ArgAction::SetTrue)]
    display_config: bool,
    /// Kill the running daemon and exit
    #[arg(short = 'k', long = "kill", action = ArgAction::SetTrue)]
    kill: bool,
    /// Log format preset: full, journald, syslog, compact, debug
    #[arg(long = "log-format", value_name = "FORMAT")]
    log_format: Option<String>,
    /// Log to systemd journald instead of stderr
    #[arg(long = "log-systemd", action = ArgAction::SetTrue)]
    log_systemd: bool,
}

unsafe extern "C" {
    fn aircrab_set_configfile(s: *const c_char);
    fn aircrab_set_port(port: c_int);
    fn aircrab_set_name(s: *const c_char);
    fn aircrab_set_output(s: *const c_char);
    fn aircrab_add_verbose();
    fn aircrab_set_display_config();
    fn aircrab_set_kill();
    fn aircrab_set_log_format(s: *const c_char) -> c_int;
    fn aircrab_set_log_systemd();
}

fn to_c(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").expect("empty CString"))
}

/// # Safety
/// `argv` must be null or point to `argc` valid C string pointers;
/// `should_exit` must point to a writable `c_int`.
// argc/argv mirror the C prototype; similar_names is unavoidable here.
#[allow(clippy::similar_names)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aircrab_parse_options(
    argc: c_int,
    argv: *const *const c_char,
    should_exit: *mut c_int,
) -> c_int {
    unsafe { *should_exit = 0 };
    let prog = if argv.is_null() {
        "shairport-sync".to_string()
    } else {
        let argv0 = unsafe { *argv };
        if argv0.is_null() {
            "shairport-sync".to_string()
        } else {
            unsafe { CStr::from_ptr(argv0) }.to_string_lossy().into_owned()
        }
    };
    let mut args: Vec<String> = Vec::new();
    if !argv.is_null() {
        for i in 1..argc.max(0) {
            let elem = unsafe { *argv.add(i.cast_unsigned() as usize) };
            if elem.is_null() {
                break;
            }
            args.push(unsafe { CStr::from_ptr(elem) }.to_string_lossy().into_owned());
        }
    }
    let mut full = vec![prog];
    full.extend(args);
    match Cli::try_parse_from(full) {
        Ok(cli) => {
            if let Some(f) = &cli.configfile {
                unsafe { aircrab_set_configfile(to_c(f).as_ptr()) };
            }
            if let Some(p) = cli.port {
                unsafe { aircrab_set_port(p) };
            }
            if let Some(n) = &cli.name {
                unsafe { aircrab_set_name(to_c(n).as_ptr()) };
            }
            if let Some(o) = &cli.output {
                unsafe { aircrab_set_output(to_c(o).as_ptr()) };
            }
            for _ in 0..cli.verbose {
                unsafe { aircrab_add_verbose() };
            }
            if cli.display_config {
                unsafe { aircrab_set_display_config() };
            }
            if cli.kill {
                unsafe { aircrab_set_kill() };
            }
            if cli.log_systemd {
                unsafe { aircrab_set_log_systemd() };
            }
            if let Some(f) = &cli.log_format {
                let cstr = to_c(f);
                if unsafe { aircrab_set_log_format(cstr.as_ptr()) } != 0 {
                    let _ = writeln!(
                        std::io::stderr(),
                        "Invalid --log-format \"{f}\". Expected one of: full, journald, syslog, compact, debug."
                    );
                    unsafe { *should_exit = 1 };
                    return 1;
                }
            }
            0
        }
        Err(e) => {
            let _ = e.print();
            unsafe { *should_exit = 1 };
            i32::from(e.use_stderr())
        }
    }
}
