#!/bin/sh
# Wrapper for hermetic goldplate cases (invoked as ./fakeroot/run.sh with cwd =
# tests/golden_cli). Puts the fake tools first in PATH *inside* the proot guest and
# binds the checkout to the fixed path /aircrab plus fixed system-info files, so the
# binary's output never leaks the host's paths, uname, os-release or mdns behavior.
# /dev/shm is shadowed by an empty dir: on the reference machine (the Pi) a real or
# stale nqptp segment may live there, and the AP2 build then dies with
# "NQPTP service ... does not seem to be initialised" (present-but-zeroed shm) or
# uses it -- either way different from CI runners, where no shm exists. With the
# shadow, shm_open gets ENOENT everywhere: "NQPTP service not found" + auto -> classic
# fallback, which is the deterministic path the goldens record.
# (goldplate's "environment" field cannot be used for PATH: its values are not
# ${VAR}-spliced and would replace PATH wholesale.)
PATH="/aircrab/fakeroot/bin:$PATH"
export PATH
exec proot \
  -b .:/aircrab \
  -b ./fakeroot/etc/os-release:/etc/os-release \
  -b ./fakeroot/empty:/sys/firmware/devicetree/base/model \
  -b ./fakeroot/dev-shm:/dev/shm \
  -w /aircrab \
  /aircrab/goldplate.d/shairport-sync-bin "$@"
