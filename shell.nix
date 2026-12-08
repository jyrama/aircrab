# aircrab dev shell: build deps for the C trees + harness/test tools.
# nixpkgs is pinned by lon (lon.nix/lon.lock, SRI hash; updates via the lon bot
# workflow). Override locally with LON_OVERRIDE_nixpkgs=/path/to/nixpkgs.
let
  sources = import ./lon.nix;
in
{ pkgs ? import sources.nixpkgs { } }:

pkgs.mkShell {
  packages = with pkgs; [
    autoconf
    automake
    libtool
    m4
    pkg-config
    popt
    libconfig
    openssl
    ffmpeg
    pipewire # --with-pipewire backend (libpipewire-0.3)
    avahi
    gcc
    gnumake
    python3
    proot
    # Rust toolchain for the rust/ workspace (aircrab-cli staticlib)
    cargo
    rustc
    # AirPlay 2 (--with-airplay-2) deps, per nixpkgs' shairport-sync package.nix
    libplist
    libplist.bin
    libsodium
    libgcrypt
    libuuid
    unixtools.xxd
    haskellPackages.goldplate
  ];
}
