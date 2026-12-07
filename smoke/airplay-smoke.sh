#!/bin/sh
# AirPlay smoketest -- machine-checkable half. Run this ON the Pi while a
# shairport-sync instance built from this repo is running (start it with
# smoke/airplay.conf for an isolated test instance on port 55000).
#
# Usage: ./smoke/airplay-smoke.sh [host] [port]     default: localhost 55000
#
# AirPlay 1 (classic) is deprecated -- this smoketest targets AirPlay 2 only, so
# nqptp MUST be running with its shm interface present before connecting.
#
# The Apple-device half is manual (a human with an iPhone/Mac):
#   1. On the Apple device, open Control Center / Music -> AirPlay speaker list.
#      "aircrab-smoke" must appear (mDNS via avahi).
#   2. Tap it, pair if asked (PIN is in the instance log), play audio -> sound
#      must come out of the Pi's speakers, and the log must show an AirPlay 2
#      session.
#   3. Pause/play/volume from the Apple device must work and show in the log.
#   4. Disconnect -> the instance keeps running.
set -u
host=${1:-localhost}
port=${2:-55000}
fails=0

ok()   { echo "ok    $1"; }
fail() { echo "FAIL  $1"; fails=$((fails + 1)); }

# 1. TCP port listening
if (exec 3<>"/dev/tcp/$host/$port") 2>/dev/null; then
  ok "RTSP port $port on $host is listening"
  exec 3>&- 3<&- 2>/dev/null
else
  fail "nothing listening on $host:$port"
fi

# 2. mDNS advertisement visible (avahi)
if command -v avahi-browse >/dev/null 2>&1; then
  if avahi-browse -t -r _raop._tcp 2>/dev/null | grep -q "port.*$port"; then
    ok "_raop._tcp advertised with port $port"
  else
    fail "no _raop._tcp service on port $port (avahi-browse)"
  fi
else
  echo "skip  avahi-browse not installed; check discovery on the Apple device instead"
fi

# 3. RTSP OPTIONS + GET /info, spoken as raw RTSP over /dev/tcp. The control
#    port speaks RTSP, not HTTP (status line "RTSP/1.0 200 OK"), and a minimal
#    system's curl may be built without RTSP support -- so send the request
#    ourselves and read whatever comes back (2s cap per request).
#    For manual probing, the nix dev shell ships a small RTSP-capable curl;
#    plain 'curl -v rtsp://$host:$port/' sends OPTIONS (curl's default RTSP
#    method -- note --rtsp-request was removed upstream in curl 8.x, and the
#    RTSP method set has no GET, so /info is covered by the raw probe above).
rtsp_probe() { # method path -> stdout: the full response, CRs stripped
  ( exec 3<>"/dev/tcp/$host/$port" 2>/dev/null || exit 1
    printf '%s %s RTSP/1.0\r\nCSeq: 1\r\n\r\n' "$1" "$2" >&3
    timeout 2 cat <&3 ) 2>/dev/null | tr -d '\r'
}
resp=$(rtsp_probe OPTIONS '*')
case "$resp" in
  "RTSP/1.0 200"*) ok "RTSP OPTIONS -> 200" ;;
  *) fail "RTSP OPTIONS -> $(printf '%s\n' "$resp" | head -1)" ;;
esac
resp=$(rtsp_probe GET /info)
case "$resp" in
  *deviceid*) ok "RTSP GET /info returns device info" ;;
  *) fail "RTSP GET /info did not return device info" ;;
esac

# 4. nqptp running with its shm interface (AirPlay 2 timing -- required)
if pgrep -x nqptp >/dev/null 2>&1 || ls /dev/shm/nqptp* >/dev/null 2>&1; then
  ok "nqptp running / shm interface present"
else
  fail "nqptp not running and no /dev/shm/nqptp* -- AirPlay 2 needs it"
fi

# 5. no fatal errors in a recent log, if one was given
if [ -n "${LOG:-}" ] && [ -f "$LOG" ]; then
  if grep -q "fatal error" "$LOG"; then
    fail "log $LOG contains fatal errors:"
    grep "fatal error" "$LOG" | head -3
  else
    ok "no fatal errors in $LOG"
  fi
fi

if [ "$fails" -gt 0 ]; then
  echo "$fails check(s) failed"
  exit 1
fi
echo "all machine checks passed -- now do the Apple-device steps (see header comment)"
