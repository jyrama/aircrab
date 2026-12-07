#!/usr/bin/env bash
# CI smoke startup check: boot nqptp + shairport-sync from build-ci/ and run
# the machine checks of smoke/airplay-smoke.sh against the local instance.
# Runs inside the nix dev shell, after ci/build-and-smoke.sh:
#   nix-shell --run ./ci/smoke-run.sh
# Everything on unprivileged high ports (nqptp via --ptp-ports, shairport-sync
# via smoke/airplay-ci.conf on port 55000 with the dummy backend).
set -u
cd "$(dirname "$0")/.."

nqptp_log=/tmp/aircrab-nqptp.log
ss_log=/tmp/aircrab-shairport.log

# Hermetic mDNS: the external-mdns backend execs avahi-publish-service, which
# does not exist on the runner (its child would die with a "fatal error" log
# line). Give it a no-op stub -- same trick as the hermetic proot goldens.
fakebin=/tmp/aircrab-fakebin
mkdir -p "$fakebin"
printf '#!/bin/sh\nexit 0\n' >"$fakebin/avahi-publish-service"
chmod +x "$fakebin/avahi-publish-service"

./build-ci/nqptp/nqptp --ptp-ports=55319,55320 >"$nqptp_log" 2>&1 &
nqptp_pid=$!
PATH="$fakebin:$PATH" ./build-ci/shairport-sync/shairport-sync -c smoke/airplay-ci.conf >"$ss_log" 2>&1 &
ss_pid=$!
cleanup() { kill "$ss_pid" "$nqptp_pid" 2>/dev/null; wait 2>/dev/null; }
trap cleanup EXIT

# wait for the RTSP port (up to ~20s)
up=0
for _ in $(seq 1 40); do
  if (exec 3<>/dev/tcp/127.0.0.1/55000) 2>/dev/null; then up=1; break; fi
  sleep 0.5
done
if [ "$up" != 1 ]; then
  echo "FAIL  shairport-sync did not start listening on 127.0.0.1:55000" >&2
  echo "--- nqptp log tail:" >&2; tail -5 "$nqptp_log" >&2 2>/dev/null
  echo "--- shairport-sync log tail:" >&2; tail -20 "$ss_log" >&2 2>/dev/null
  exit 1
fi

# run with bash (not sh): the smoke script uses /dev/tcp, which needs bash's
# net redirections. mDNS check self-skips (no avahi-browse in the nix shell).
LOG="$ss_log" bash smoke/airplay-smoke.sh 127.0.0.1 55000
rc=$?
echo "--- shairport-sync log tail:"
tail -5 "$ss_log" 2>/dev/null
exit $rc
