#!/usr/bin/env python3
"""nqptp harness entry point. Build steps live in the Rust aircrab-build binary.

Modes:
  check       (default) build nqptp from the C tree, run the shm/control harness
  capture     same, but capture the -V golden
  util-check  differential harness: original C general-utilities.c,
              nqptp-utilities.c and nqptp-clock-sources.c vs the Rust ports
  rust-check  build nqptp against the Rust seam (Rust general-utilities,
              nqptp-utilities and nqptp-clock-sources plus tracing-subscriber
              logging; debug.h symbols defined in Rust), then run the same
              shm/control harness
"""
import argparse
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
NQPTP = os.path.dirname(HERE)
REPO = os.path.dirname(NQPTP)
RUST = os.path.join(REPO, "rust")


def build(subcommand):
    subprocess.run(
        [
            "cargo", "run", "--release", "--manifest-path", os.path.join(RUST, "Cargo.toml"),
            "-p", "aircrab-build", "--", subcommand,
        ],
        check=True,
    )


def run_shm_harness(mode, binary):
    rc = subprocess.run(
        [
            sys.executable, os.path.join(HERE, "shm_harness.py"),
            "--mode", mode,
            "--binary", binary,
            "--header", os.path.join(NQPTP, "nqptp-shm-structures.h"),
            "--golden", os.path.join(HERE, "golden"),
        ]
    ).returncode
    sys.exit(rc)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("mode", choices=["check", "capture", "util-check", "rust-check"],
                    nargs="?", default="check")
    args = ap.parse_args()

    if args.mode in ("check", "capture"):
        build("nqptp")
        run_shm_harness(args.mode, os.path.join(HERE, "build", "nqptp"))
    elif args.mode == "rust-check":
        build("nqptp-rust")
        run_shm_harness("check", os.path.join(HERE, "build-rust", "nqptp"))
    else:
        build("util-harness")
        subprocess.run([os.path.join(HERE, "build", "util_harness")], check=True)


if __name__ == "__main__":
    main()
