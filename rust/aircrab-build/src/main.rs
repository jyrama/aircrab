//! Build scripting for the nqptp harnesses: compiles the C tree / differential
//! harness with `cc` and drives cargo for the Rust staticlibs.
//! Invoked by nqptp/harness/run.py.

use std::path::{Path, PathBuf};
use std::process::Command;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "aircrab-build", about = "build the nqptp harness binaries")]
struct Cli {
    #[command(subcommand)]
    command: Command_,
}

#[derive(Subcommand)]
enum Command_ {
    /// Build nqptp from the C tree into nqptp/harness/build/nqptp
    Nqptp,
    /// Build nqptp against the Rust seam (`general_utilities_shim.c` +
    /// `nqptp_utilities_shim.c` + staticlib; the staticlib also provides the
    /// `debug.h` logging symbols, so `general-utilities.c`, `nqptp-utilities.c`
    /// and `debug.c` are not compiled) into nqptp/harness/build-rust/nqptp
    NqptpRust,
    /// Build the C-vs-Rust differential harness into `nqptp/harness/build/util_harness`
    UtilHarness,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rust/aircrab-build has a parent")
        .to_path_buf()
}

fn repo_root() -> PathBuf {
    workspace_root()
        .parent()
        .expect("rust/ has a parent")
        .to_path_buf()
}

fn cargo_build_util() {
    let status = Command::new("cargo")
        .args(["build", "--release", "--package", "aircrab-util"])
        .current_dir(workspace_root())
        .status()
        .expect("failed to run cargo");
    assert!(status.success(), "cargo build -p aircrab-util failed");
}

fn util_staticlib() -> PathBuf {
    workspace_root().join("target/release/libaircrab_util.a")
}

fn write_config_h(out: &Path) {
    std::fs::create_dir_all(out).expect("create build dir");
    std::fs::write(
        out.join("config.h"),
        "#define CONFIG_FOR_LINUX 1\n#define VERSION \"harness\"\n#define PACKAGE_NAME \"nqptp\"\n#define PACKAGE_VERSION \"harness\"\n",
    )
    .expect("write config.h");
}

fn base_cc(nqptp: &Path, out: &Path) -> Command {
    let mut cmd = Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".to_string()));
    cmd.arg("-fno-common")
        .arg("-Wall")
        .arg("-Wextra")
        .arg("-pthread")
        .arg(format!("-I{}", nqptp.display()))
        .arg(format!("-I{}", out.display()))
        .arg("--include")
        .arg(out.join("config.h"));
    cmd
}

#[allow(clippy::too_many_arguments)]
fn cc(nqptp: &Path, out: &Path, binary: &str, utilities_src: &Path, clock_sources_src: &Path, control_port_src: &Path, extra_sources: &[&Path], with_debug_c: bool, link_rust: bool) {
    let mut cmd = base_cc(nqptp, out);
    cmd.arg("-o")
        .arg(out.join(binary));
    cmd.arg(nqptp.join("nqptp.c"))
        .arg(clock_sources_src)
        .arg(nqptp.join("nqptp-message-handlers.c"))
        .arg(control_port_src)
        .arg(utilities_src);
    for src in extra_sources {
        cmd.arg(src);
    }
    if with_debug_c {
        cmd.arg(nqptp.join("debug.c"));
    }
    if link_rust {
        cmd.arg("-DAIRCRAB_RUST_SEAM");
        cmd.arg(util_staticlib());
        cmd.arg("-lpthread").arg("-ldl").arg("-lm");
    }
    let status = cmd.status().expect("failed to run cc");
    assert!(status.success(), "cc failed building {binary}");
}

fn main() {
    let cli = Cli::parse();
    let repo = repo_root();
    let nqptp = repo.join("nqptp");
    let harness = nqptp.join("harness");

    match cli.command {
        Command_::Nqptp => {
            let out = harness.join("build");
            write_config_h(&out);
            cc(&nqptp, &out, "nqptp", &nqptp.join("nqptp-utilities.c"), &nqptp.join("nqptp-clock-sources.c"), &nqptp.join("nqptp-control-port.c"), &[&nqptp.join("general-utilities.c"), &nqptp.join("nqptp-goodbye.c"), &nqptp.join("nqptp-awakening.c")], true, false);
        }
        Command_::NqptpRust => {
            cargo_build_util();
            let out = harness.join("build-rust");
            write_config_h(&out);
            cc(
                &nqptp,
                &out,
                "nqptp",
                &nqptp.join("nqptp_utilities_shim.c"),
                &nqptp.join("nqptp_clock_sources_shim.c"),
                &nqptp.join("nqptp_control_port_shim.c"),
                &[&nqptp.join("general_utilities_shim.c"), &nqptp.join("nqptp_goodbye_shim.c"), &nqptp.join("nqptp_awakening_shim.c")],
                false,
                true,
            );
        }
        Command_::UtilHarness => {
            cargo_build_util();
            let out = harness.join("build");
            write_config_h(&out);
            let mut cmd = base_cc(&nqptp, &out);
            cmd.arg("-o")
                .arg(out.join("util_harness"))
                .arg(harness.join("util_harness.c"))
                .arg(nqptp.join("general-utilities.c"))
                .arg(nqptp.join("nqptp-utilities.c"))
                .arg(nqptp.join("nqptp-clock-sources.c"))
                .arg(util_staticlib())
                .arg("-lpthread")
                .arg("-ldl")
                .arg("-lm");
            let status = cmd.status().expect("failed to run cc");
            assert!(status.success(), "cc failed building util_harness");
        }
    }
}
