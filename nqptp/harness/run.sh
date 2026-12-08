#!/bin/sh
# Modes:
#   check       (default) build nqptp from the C tree, run the shm/control harness
#   util-check  differential harness: original C general-utilities vs Rust port
#   rust-check  build nqptp against the Rust general-utilities (extern "C" seam),
#               then run the same shm/control harness
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname "$here")
mode=${1:-check}
case "$mode" in
  check | capture)
    "$here/build.sh"
    exec python3 "$here/shm_harness.py" --mode "$mode" --binary "$here/build/nqptp" \
      --header "$root/nqptp-shm-structures.h" --golden "$here/golden"
    ;;
  util-check)
    "$here/build-util.sh"
    exec "$here/build/util_harness"
    ;;
  rust-check)
    "$here/build-rust.sh"
    exec python3 "$here/shm_harness.py" --mode check --binary "$here/build-rust/nqptp" \
      --header "$root/nqptp-shm-structures.h" --golden "$here/golden"
    ;;
  *)
    echo "usage: $0 [check|capture|util-check|rust-check]" >&2
    exit 2
    ;;
esac
