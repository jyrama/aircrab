#!/usr/bin/env bash
# Capture the goldplate expectations with the EXACT CI build. Run once on the
# reference machine (the Pi), from anywhere:
#   nix-shell --run ./ci/capture-goldens.sh
#
# Why a script: the goldens embed the build -- the -V/-h version string contains
# the configure flags (e.g. -AirPlay2-smi11-PipeWire-...) and -h lists the
# compiled backends. Capturing with any other binary (stale build-ci, hand-rolled
# configure) produces goldens that CI rejects, because CI copies its fresh
# build over goldplate.d/shairport-sync-bin before running the cases. The binary
# itself is gitignored; only *.goldplate/*.stdout/*.stderr are committed.
set -euo pipefail
cd "$(dirname "$0")/.."

nix-shell --run ./ci/build-and-smoke.sh
# regenerate the case specs from matrix.txt first (this wipes goldplate.d,
# including old expectations -- 'goldplate --fix' recaptures them all below)
shairport-sync/tests/golden_cli/gen-goldplate.sh
cp build-ci/shairport-sync/shairport-sync shairport-sync/tests/golden_cli/goldplate.d/shairport-sync-bin
nix-shell --run 'goldplate --fix shairport-sync/tests/golden_cli/goldplate.d'

echo
echo "review and commit the captured expectations:"
echo "  git add shairport-sync/tests/golden_cli/goldplate.d"
echo "check locally (what CI runs):"
echo "  nix-shell --run 'goldplate -j4 shairport-sync/tests/golden_cli/goldplate.d'"
echo "regenerate the case specs themselves only when matrix.txt changes:"
echo "  shairport-sync/tests/golden_cli/gen-goldplate.sh"
