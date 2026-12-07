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
    gcc
    gnumake
    python3
    proot
    libplist
    libsodium
    xxd
    haskellPackages.goldplate
  ];
}
