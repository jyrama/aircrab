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
| `abi/` | Canonical `nqptp-shm-structures.h` (SMI v11) — single source of truth for the shm ABI. `check-sync.sh` fails if the copies in the legacy trees drift; `check-layout.c` locks the struct layout at compile time. |
| `nqptp/` | Legacy C tree, ported piece by piece. `harness/` = shm/control-port tests; `--ptp-ports=E,G` lets tests run without privileged ports. |
| `shairport-sync/` | Legacy C tree, ported piece by piece. `tests/golden_cli/` = golden CLI harness (`harness.sh`, `matrix.txt`) + goldplate cases (`goldplate.d/`). |
| `rust/` | Cargo workspace for the ported Rust code (first crate: `aircrab-cli`, see the m1 branch). |
| `shell.nix` | Dev shell with all build deps (autoconf, popt, libconfig, openssl, ffmpeg, cargo, goldplate, proot, …). nixpkgs pinned by rev via `fetchTarball` (the lon branch moves this to `lon.nix`/`lon.lock`). |
| `ci/` | `build-and-smoke.sh` — one-shot build of both trees + CLI smoke test (same as CI). |
| `.github/workflows/` | `ci.yml` (tests/builds), `lon-update.yml` (lon pin bot, on the lon branch). |

## Branches

| Branch | PR | Contents |
| --- | --- | --- |
| `main` | — | Milestone 0: monorepo, `abi/`, harnesses. |
| `vibe/ci-workflow-98c226` | [#1](https://github.com/jyrama/aircrab/pull/1) | CI (Lix, no Actions cache), goldplate wiring, hermetic proot cases, ffmpeg decoder. |
| `vibe/lon-pin-98c226` | — | nikstur/lon pinning of nixpkgs (`lon.nix`/`lon.lock`) + update bot; nixpkgs on `nixos-26.05`. |
| `vibe/m1-clap-cli-98c226` | — | Milestone 1: clap-based Rust CLI parser behind an `extern "C"` seam. |
| `vibe/hardening-98c226` | — | ABI compile-time layout lock + PipeWire-only CI build variant. |

## Building

Everything builds with the deps from the root `shell.nix`. With Nix/Lix installed:

```console
$ nix-shell        # enters the dev shell (autoconf, popt, libconfig, openssl, ffmpeg, gcc, make, cargo, proot, goldplate)
```

On a non-Nix system, install the equivalents, e.g. Debian/Ubuntu:
`apt install build-essential autoconf automake libtool pkg-config libpopt-dev libconfig-dev libssl-dev libavcodec-dev`.

### One-shot build + smoke (same as CI)

```console
$ nix-shell --run ./ci/build-and-smoke.sh
# binaries land in build-ci/nqptp/nqptp and build-ci/shairport-sync/shairport-sync (gitignored)
```

### Manual per-tree builds (out-of-tree)

```console
# nqptp
$ cd nqptp && autoreconf -i && cd ..
$ mkdir -p build-ci/nqptp && cd build-ci/nqptp
$ ../../nqptp/configure --without-systemd-startup && make

# shairport-sync, minimal (CI + harness; ffmpeg decoder, external mdns):
$ cd shairport-sync && autoreconf -i && cd ..
$ mkdir -p build-ci/shairport-sync && cd build-ci/shairport-sync
$ ../../shairport-sync/configure --with-stdout --with-dummy --with-ssl=openssl --with-external-mdns --with-ffmpeg --without-systemd-startup --without-systemv-startup && make

# shairport-sync, real Pi build (PipeWire backend, avahi mdns, openssl):
$ ../../shairport-sync/configure --with-pipewire --with-avahi --with-ssl=openssl && make
```

The golden-CLI harness can also build shairport-sync itself
(`shairport-sync/tests/golden_cli/harness.sh build`, flags overridable via `CONFIGURE_FLAGS`);
nqptp has an autotools-free harness build (`nqptp/harness/build.sh`, direct cc).

## Test harnesses

Rule of thumb: **capture goldens once on the reference machine, then `check` after every change.**
Never use `-k`/`--kill` in tests (it would kill the live daemon on the Pi).

### nqptp shm/control-port harness

```console
$ ./nqptp/harness/run.sh capture     # first time only
$ ./nqptp/harness/run.sh check       # after every change
```

### shairport-sync golden CLI tests (goldplate — what CI runs)

Same matrix as `matrix.txt`, but as goldplate cases (`goldplate.d/`). Every case runs under
**proot with a fake root** (`fakeroot/`): the checkout is bound to `/aircrab`, `PATH` is
prepended with `fakeroot/bin` (fixed `uname`, `avahi-publish-service`, `mDNSPublish`), and
`/etc/os-release`/devicetree are bound to fixed files — so goldens never leak the capturing
machine's paths, hostname, kernel, OS or mdns behavior. Capture **once** on the reference
machine (must use the CI build so `-V`/`-h` match), then check:

```console
$ nix-shell --run ./ci/build-and-smoke.sh
$ cp build-ci/shairport-sync/shairport-sync shairport-sync/tests/golden_cli/goldplate.d/shairport-sync-bin
$ nix-shell --run 'goldplate --fix shairport-sync/tests/golden_cli/goldplate.d'   # capture expectations (once)
$ git add shairport-sync/tests/golden_cli/goldplate.d                             # commit the *.stdout/*.stderr
$ nix-shell --run 'goldplate -j4 shairport-sync/tests/golden_cli/goldplate.d'     # check (36 asserts; CI runs this)
```

Regenerate the case specs only when `matrix.txt` changes:
`shairport-sync/tests/golden_cli/gen-goldplate.sh`.
(`tests/golden_cli/harness.sh capture|check` is the older plain-diff variant of the same
matrix into `golden/` — handy locally, not used by CI.)

### ABI consistency

```console
$ ./abi/check-sync.sh                  # header copies in both trees are byte-identical
$ cc -I abi -fsyntax-only abi/check-layout.c   # compile-time lock of the SMI v11 layout
```

## CI

`.github/workflows/ci.yml` (PR [#1](https://github.com/jyrama/aircrab/pull/1)) runs on every push
to `main`/`vibe/**` and every PR, on `ubuntu-24.04` **and** `ubuntu-24.04-arm`:

| Job | What it does |
| --- | --- |
| `harness` | `abi/check-sync.sh` + `nqptp/harness/run.sh check` — no Nix needed. |
| `shairport-build` | Builds both trees via `nix-shell --run ./ci/build-and-smoke.sh`, smoke-tests the CLI (`-V`, `-h`, bogus option must fail), runs a proot fake-root sanity check, and runs the goldplate suite once expectations are committed. |

Notes:

- **Lix** is installed by invoking the official `lix-installer` directly (multi-user). There is
  **no GitHub Actions cache anywhere**: `actions/cache` restores of tar'd `/nix` stores were
  corrupting hardlinked files (`/nix/store/.links`) and breaking the store DB. Packages are
  fetched from `cache.lix.systems` + `cache.nixos.org` on every run (~2 min).
- `shell.nix` pins nixpkgs to a fixed rev via `fetchTarball` (no channels). The
  `vibe/lon-pin-98c226` branch replaces this with a **lon** pin (`lon.nix`/`lon.lock`, SRI hash,
  `LON_OVERRIDE_nixpkgs` for local overrides) plus the `lon bot github` update workflow.
