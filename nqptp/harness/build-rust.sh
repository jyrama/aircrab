#!/bin/sh
# Build nqptp with general-utilities.c replaced by the Rust port (via
# general_utilities_shim.c + libaircrab_nqptp_util.a): proves the extern "C"
# seam end to end.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname "$here")
repo=$(dirname "$root")
out="$here/build-rust"
mkdir -p "$out"
printf '#define CONFIG_FOR_LINUX 1\n#define VERSION "harness"\n#define PACKAGE_NAME "nqptp"\n#define PACKAGE_VERSION "harness"\n' > "$out/config.h"
cd "$repo/rust"
cargo build --release --package aircrab-nqptp-util
cd "$root"
${CC:-cc} -fno-common -Wall -Wextra -pthread -I. -I"$out" --include "$out/config.h" \
  -o "$out/nqptp" nqptp.c nqptp-clock-sources.c nqptp-message-handlers.c \
  nqptp-utilities.c "$here/general_utilities_shim.c" debug.c \
  "$repo/rust/target/release/libaircrab_nqptp_util.a" -lpthread -ldl -lm
