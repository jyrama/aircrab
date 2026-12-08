#!/usr/bin/env bash
set -e
cd nqptp
autoreconf -i
cd ..
mkdir -p build-ci/nqptp && cd build-ci/nqptp
../../nqptp/configure --without-systemd-startup
make -j2
./nqptp -V
cd ../..
cd shairport-sync
autoreconf -i
# keep generated files newer than their sources so make(1) does not re-run
# autoheader via the 'missing' script on every VPATH build (flaky timestamp races)
touch aclocal.m4 configure config.h.in Makefile.in
cd ..
mkdir -p build-ci/shairport-sync && cd build-ci/shairport-sync
../../shairport-sync/configure --with-stdout --with-dummy --with-pipewire --with-ssl=openssl --with-external-mdns --with-ffmpeg --with-airplay-2 --without-systemd-startup --without-systemv-startup
make -j2
./shairport-sync -V
./shairport-sync -h | head -3
if ./shairport-sync --bogus-option 2>/dev/null; then
  echo "bogus option was accepted" >&2
  exit 1
fi
# proot fake-root sanity (the goldplate cases run the binary this way)
proot -b "$PWD":/aircrab -w /aircrab /aircrab/shairport-sync -V
cd ../..
# PipeWire-only build: the only audio backend we keep (all other backends default
# to off; the minimal build above uses --with-stdout --with-dummy for the harness)
mkdir -p build-ci/shairport-sync-pw && cd build-ci/shairport-sync-pw
../../shairport-sync/configure --with-pipewire --with-avahi --with-ssl=openssl --with-ffmpeg --without-systemd-startup --without-systemv-startup
make -j2
./shairport-sync -V
