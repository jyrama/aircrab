#!/bin/sh
# Build the differential harness: original C general-utilities.c plus the
# Rust port (libaircrab_nqptp_util.a) side by side.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname "$here")
repo=$(dirname "$root")
out="$here/build"
mkdir -p "$out"
printf '#define CONFIG_FOR_LINUX 1\n#define VERSION "harness"\n#define PACKAGE_NAME "nqptp"\n#define PACKAGE_VERSION "harness"\n' > "$out/config.h"
cd "$repo/rust"
cargo build --release --package aircrab-nqptp-util
cd "$root"
${CC:-cc} -fno-common -Wall -Wextra -pthread -I. -I"$out" --include "$out/config.h" \
  -o "$out/util_harness" "$here/util_harness.c" general-utilities.c \
  "$repo/rust/target/release/libaircrab_nqptp_util.a" -lpthread -ldl -lm
