#!/bin/sh
# Wrapper for hermetic goldplate cases (invoked as ./fakeroot/run.sh with cwd =
# tests/golden_cli). Puts the fake tools first in PATH *inside* the proot guest and
# binds the checkout to the fixed path /aircrab plus fixed system-info files, so the
# binary's output never leaks the host's paths, uname, os-release or mdns behavior.
# (goldplate's "environment" field cannot be used for this: its values are not
# ${VAR}-spliced and would replace PATH wholesale.)
PATH="/aircrab/fakeroot/bin:$PATH"
export PATH
exec proot \
  -b .:/aircrab \
  -b ./fakeroot/etc/os-release:/etc/os-release \
  -b ./fakeroot/empty:/sys/firmware/devicetree/base/model \
  -w /aircrab \
  /aircrab/goldplate.d/shairport-sync-bin "$@"
