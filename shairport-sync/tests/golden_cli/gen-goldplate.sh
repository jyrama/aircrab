#!/bin/sh
# Generates goldplate cases (goldplate.d/<case>.goldplate) from matrix.txt.
# goldplate specs are JSON: command + arguments + asserts; expected stdout/stderr
# live in separate files (goldplate.d/<case>.stdout/.stderr) that 'goldplate --fix'
# creates on the reference machine.
#
# Hermetic execution: every case runs under proot with a fake root so the output
# cannot leak runtime paths of the capturing machine:
#   - the checkout dir (goldplate's cwd, ".") is bound to the fixed path /aircrab,
#     so getcwd/realpath in log lines is always /aircrab/...
#   - /etc/os-release and the ARM devicetree model file are bound to fixed files
#     from fakeroot/ (all binds are relative, so committed specs have no absolute paths)
#   - /dev/shm is shadowed by the empty fakeroot/dev-shm dir, so the AP2 build always
#     takes the "NQPTP service not found" path, on the Pi and on CI runners alike
#     (a stale nqptp segment on the host would otherwise change the output or die)
#   - fakeroot/run.sh puts fakeroot/bin first in PATH *inside* the guest, so popen'd
#     `uname -a` and the mdns helper `avahi-publish-service`/`mDNSPublish` resolve to
#     fixed fakes (binding /bin/uname directly does NOT work: on NixOS the real uname
#     sits earlier in PATH). goldplate's "environment" field cannot do this: its
#     values are not ${VAR}-spliced and would clobber PATH.
# Usage:
#   gen-goldplate.sh                     # (re)generate goldplate.d -- only when matrix.txt changes
#   nix-shell --run ./ci/capture-goldens.sh   # capture expectations (reference machine; the ONLY
#                                             # supported way -- it builds with the CI flags and
#                                             # runs the capture itself)
#   nix-shell --run 'goldplate -j4 shairport-sync/tests/golden_cli/goldplate.d'   # check (what CI runs)
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
out="$here/goldplate.d"
timeout=${TIMEOUT:-8}
rm -rf "$out"
mkdir -p "$out"
while IFS='|' read -r name args; do
  case $name in ''|\#*) continue ;; esac
  # Expected exit codes, from shairport.c: -h/-V exit(EXIT_SUCCESS) when they are
  # argv[1]; -X alone (argc==2) prints config and exit(EXIT_SUCCESS); bad options and
  # config errors go through die() -> EXIT_FAILURE; cases that keep running are
  # killed by timeout -> 124.
  case $name in
    live_*|displayconfig_opts) ec=124 ;;
    bad_*|missing_arg|config_broken) ec=1 ;;
    *) ec=0 ;;
  esac
  eval "set -- $args"
  python3 - "$out/$name.goldplate" "$name" "$ec" "$timeout" "$@" <<'PY'
import json, sys
path, name, ec, timeout = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
args = sys.argv[5:]
# proot fake root: fixed view of the checkout + fixed system-info files
wrapper = ["./fakeroot/run.sh"]
# Normalize the same nondeterministic bits harness.sh strips: the leading
# elapsed-time prefix and [HH:MM:SS.mmm] log timestamps (PCRE, multiline).
post = [
    {"pattern": r"^[ \t]*[0-9]+\.[0-9]+[ \t]+", "replacement": ""},
    {"pattern": r"\[[ \t]*[0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]+\]", "replacement": ""},
    # strip the tracing-subscriber prefix from the Rust logging seam
    # ("2026-12-08T14:26:22.894522Z  INFO aircrab_util::logging: ")
    {"pattern": r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z[ \t]+(TRACE|DEBUG|INFO|WARN|ERROR)[ \t]+\S+:[ \t]+", "replacement": ""},
    # strip source line numbers from debug output ("shairport.c:1234") so the
    # goldens survive refactors that shift line numbers
    {"pattern": r"\.c:[0-9]+", "replacement": ".c:"},
]
spec = {
    "working_directory": "..",
    "command": "timeout",
    "arguments": [timeout] + wrapper + args,
    "asserts": [
        {"exit_code": ec},
        {"stdout": "goldplate.d/%s.stdout" % name, "post_process": post},
        {"stderr": "goldplate.d/%s.stderr" % name, "post_process": post},
    ],
}
with open(path, "w") as f:
    json.dump(spec, f, indent=4)
    f.write("\n")
PY
done < "$here/matrix.txt"
echo "wrote $out/*.goldplate -- to capture expectations, use the supported one-shot path on the"
echo "reference machine:  nix-shell --run ./ci/capture-goldens.sh   (builds with the CI flags,"
echo "puts the binary in place and captures; commit the resulting *.stdout/*.stderr)"
echo "check with:          goldplate -j4 $out"
