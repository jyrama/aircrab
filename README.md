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
| `nqptp/` | Legacy C tree + `harness/` (shm/control-port tests; `--ptp-ports=E,G` for unprivileged runs). |
| `shairport-sync/` | Legacy C tree + `tests/golden_cli/` (CLI matrix `matrix.txt`, `harness.sh`, goldplate cases `goldplate.d/`). |
| `rust/` | Cargo workspace for the ported Rust code. |
| `shell.nix` | Dev shell with all build deps; nixpkgs pinned by lon (`lon.nix`/`lon.lock`, SRI; `LON_OVERRIDE_nixpkgs` for local overrides). |
| `ci/` | `build-and-smoke.sh` — one-shot build of both trees + CLI smoke test; `smoke-run.sh` — boots nqptp + shairport-sync in CI and runs the smoke machine checks (same steps as CI). |
| `smoke/` | AirPlay 2 smoketest: `airplay-smoke.sh` (machine checks + manual Apple-device steps in its header) + `airplay.conf` (Pi test instance, pipewire) + `airplay-ci.conf` (CI instance, dummy backend). |
| `.github/workflows/` | `ci.yml` (tests/builds); `lon-update.yml` (pin bot, on the lon branch). |

## Branches

| Branch | PR | Contents |
| --- | --- | --- |
| `main` | — | Milestone 0: monorepo, `abi/`, harnesses. |
| `vibe/ci-workflow-98c226` | [#1](https://github.com/jyrama/aircrab/pull/1) | CI, goldplate wiring, hermetic proot cases, ffmpeg decoder. |
| `vibe/lon-pin-98c226` | — | lon pinning of nixpkgs + update bot (nixpkgs on `nixos-26.05`). |
| `vibe/m1-clap-cli-98c226` | — | Milestone 1: clap-based Rust CLI parser behind an `extern "C"` seam. |
| `vibe/hardening-98c226` | — | ABI compile-time layout lock + PipeWire-only CI build variant. |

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
# nqptp shm/control-port harness
$ ./nqptp/harness/run.sh capture     # first time only
$ ./nqptp/harness/run.sh check       # after every change

# shairport-sync golden CLI tests (goldplate; what CI enforces). Hermetic: cases run
# under proot via tests/golden_cli/fakeroot/run.sh -- see gen-goldplate.sh for details.
$ nix-shell --run ./ci/build-and-smoke.sh
$ cp build-ci/shairport-sync/shairport-sync shairport-sync/tests/golden_cli/goldplate.d/shairport-sync-bin
$ nix-shell --run 'goldplate --fix shairport-sync/tests/golden_cli/goldplate.d'   # capture expectations (once)
$ git add shairport-sync/tests/golden_cli/goldplate.d                             # commit the *.stdout/*.stderr
$ nix-shell --run 'goldplate -j4 shairport-sync/tests/golden_cli/goldplate.d'     # check (CI runs this)
# regenerate case specs only when matrix.txt changes:
$ shairport-sync/tests/golden_cli/gen-goldplate.sh

# ABI consistency
$ ./abi/check-sync.sh
$ cc -I abi -fsyntax-only abi/check-layout.c
```

`shairport-sync/tests/golden_cli/harness.sh capture|check` is the older plain-diff variant of
the same matrix into `golden/` — handy locally, not used by CI.

## CI

`.github/workflows/ci.yml` (PR [#1](https://github.com/jyrama/aircrab/pull/1)) runs on pushes to
`main`/`vibe/**` and PRs, on `ubuntu-26.04` and `ubuntu-26.04-arm`:

| Job | What it does |
| --- | --- |
| `harness` | ABI checks + nqptp harness — no Nix needed. |
| `shairport-build` | `nix-shell --run ./ci/build-and-smoke.sh`, then `nix-shell --run ./ci/smoke-run.sh` (boots nqptp + shairport-sync and runs `smoke/airplay-smoke.sh` machine checks), then the goldplate suite once expectations are committed. |

Details (Lix install method, substituters, why there is no Actions cache, pinning) live in
`shell.nix` and the workflow files themselves.
