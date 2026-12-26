# aircrab

Rust port of [shairport-sync](https://github.com/mikebrady/shairport-sync) (AirPlay 1/2 server)
and [nqptp](https://github.com/mikebrady/nqptp) (ad-hoc PTP server), using the incremental
rsvg-style method: **keep a stable C ABI at the seam, port piece by piece behind it, and keep the
test harnesses green at every step.**

> Compatibility rule: the only guarantee is the nqptp **shm ABI** (`abi/`). The shairport-sync
> CLI may diverge from upstream freely.

**Targets:** x86-64 and aarch64 GNU/Linux. **Audio backend:** PipeWire only.
**Endgame:** drop the separate nqptp process and its shm/UDP-9000 control channel in favor of an
in-process statime-based PTP client inside the Rust shairport-sync.

## Layout

| Path | Purpose |
| --- | --- |
| `abi/` | Canonical shm ABI header (SMI v11) + consistency/layout checks. ABI changes bump `NQPTP_SHM_STRUCTURES_VERSION` and update all copies. |
| `nqptp/` | Legacy C tree, built against the Rust seam (`general_utilities_shim.c` + `nqptp_utilities_shim.c` + `nqptp_clock_sources_shim.c` + `libaircrab_util.a`) + `harness/` (shm/control-port tests; `--ptp-ports=E,G` for unprivileged runs). |
| `shairport-sync/` | Legacy C tree (logging routed through `aircrab-util`) + `tests/golden_cli/` (CLI matrix `matrix.txt`, `harness.sh`, goldplate cases `goldplate.d/`). |
| `rust/` | Cargo workspace for the ported Rust code: `aircrab-cli` (clap CLI parser, staticlib linked into the shairport-sync build via `shairport-sync/aircrab_bridge.c`), `aircrab-util` (shared utils + tracing-subscriber logging, staticlib linked into BOTH binaries), `aircrab-build` (build tooling for the nqptp harnesses). |
| `shell.nix` | Dev shell with all build deps; nixpkgs pinned by lon (`lon.nix`/`lon.lock`, SRI; `LON_OVERRIDE_nixpkgs` for local overrides). |
| `ci/` | `build-and-smoke.sh` — one-shot build of both trees + CLI smoke test; `smoke-run.sh` — boots nqptp + shairport-sync in CI and runs the smoke machine checks (same steps as CI). |
| `smoke/` | AirPlay 2 smoketest: `airplay-smoke.sh` (machine checks + manual Apple-device steps in its header) + `airplay.conf` (Pi test instance, pipewire) + `airplay-ci.conf` (CI instance, dummy backend). |
| `.github/workflows/` | `ci.yml` (tests/builds on every push and PR). |

## Building

With Nix/Lix installed, everything comes from the root `shell.nix`:

```console
$ nix-shell                          # dev shell: all build deps + goldplate + proot
$ nix-shell --run ./ci/build-and-smoke.sh   # one-shot build of both trees + smoke (binaries in build-ci/)
```

Non-Nix systems: install the equivalent packages, e.g. Debian/Ubuntu
`apt install build-essential autoconf automake libtool pkg-config libpopt-dev libconfig-dev libssl-dev libavcodec-dev`.

Manual per-tree builds are the same steps as `ci/build-and-smoke.sh`; the only variant not
covered there is the real Pi build:

```console
$ mkdir -p build-ci/shairport-sync-pw && cd build-ci/shairport-sync-pw
$ ../../shairport-sync/configure --with-pipewire --with-avahi --with-ssl=openssl --with-airplay-2 && make
# note: --with-airplay-2 needs libplist, libsodium, plistutil and xxd (all in shell.nix);
# AirPlay 1 is deprecated in this port, so always build with AirPlay 2
```

## Test harnesses

Rule of thumb: **capture goldens once on the reference machine, then `check` after every change.**
Never use `-k`/`--kill` in tests (it would kill the live daemon on the Pi).

```console
# nqptp harnesses (needs python3, cargo, cc; first cargo run fetches crates)
$ python3 nqptp/harness/run.py capture     # first time only
$ python3 nqptp/harness/run.py check       # after every change
$ python3 nqptp/harness/run.py util-check  # C-vs-Rust differential harness
$ python3 nqptp/harness/run.py rust-check  # Rust-seam build + same shm harness
# util-check also probes dual-stack reception with IPv4/IPv6 loopback datagrams;
# without an IPv6 loopback address (::1) the IPv6 probe is skipped with a NOTE.

# shairport-sync golden CLI tests (goldplate; what CI enforces). Hermetic: cases run
# under proot via tests/golden_cli/fakeroot/run.sh -- see gen-goldplate.sh for details.
# Capture once on the reference machine with the EXACT CI build -- the goldens embed
# the build flags in the -V/-h output, so capturing with any other binary fails CI.
# ci/capture-goldens.sh does build + binary copy + 'goldplate --fix' in one go:
$ nix-shell --run ./ci/capture-goldens.sh
$ git add shairport-sync/tests/golden_cli/goldplate.d          # commit the *.goldplate/*.stdout/*.stderr
$ nix-shell --run 'goldplate -j4 shairport-sync/tests/golden_cli/goldplate.d'   # check (CI runs this)
# regenerate the case specs only when matrix.txt changes:
$ shairport-sync/tests/golden_cli/gen-goldplate.sh

# ABI consistency (byte-identical header copies + compile-time layout lock)
$ ./abi/check-sync.sh
$ cc -I abi -fsyntax-only abi/check-layout.c
```

`shairport-sync/tests/golden_cli/harness.sh capture|check` is the older plain-diff variant of
the same matrix into `golden/` — handy locally, not used by CI.

## CI

`.github/workflows/ci.yml` runs on pushes to `main`/`vibe/**` and PRs, on `ubuntu-26.04` and
`ubuntu-26.04-arm`:

| Job | What it does |
| --- | --- |
| `harness` | ABI checks (copies in sync + compile-time layout lock) + nqptp harness — no Nix needed. |
| `shairport-build` | `nix-shell --run ./ci/build-and-smoke.sh` (minimal build plus a PipeWire-only `--with-pipewire --with-avahi --with-ssl=openssl --with-ffmpeg` variant, since PipeWire is the only backend kept), then `nix-shell --run ./ci/smoke-run.sh` (boots nqptp + shairport-sync and runs `smoke/airplay-smoke.sh` machine checks), then the goldplate suite once expectations are committed. |

Details (Lix install method, substituters, why there is no Actions cache, pinning) live in
`shell.nix` and the workflow files themselves.

## TODO

- **Adopt `trim-paths`** once Rust 1.101+ is available in nixpkgs (currently pinned to an
  older rustc). Sanitizes Rust source paths in build artifacts for reproducibility.
  C `__FILE__` paths in log output are **not** covered by `trim-paths` — they are embedded
  by the C compiler. The proot fake-root sandbox in the golden CLI tests stays until all C
  has been ported to Rust and no C paths remain in log output.
