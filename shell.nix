# aircrab dev shell: build deps for the C trees + harness/test tools.
# nixpkgs is pinned by lon (lon.nix/lon.lock, SRI hash; updates via the lon bot
# workflow). Override locally with LON_OVERRIDE_nixpkgs=/path/to/nixpkgs.
let
  sources = import ./lon.nix;
  # Small curl with RTSP, for probing the AirPlay control port by hand
  # (the system curl on a minimal image is often built without RTSP).
  # RTSP is default-on in curl; pin it explicitly and strip what we don't
  # need. Verify with: curl --version   (protocols list must contain rtsp)
  curlRtsp =
    pkgs:
    (pkgs.curlMinimal.override {
      http2Support = false;
      scpSupport = false;
      gssSupport = false;
    }).overrideAttrs
      (old: {
        configureFlags = (old.configureFlags or [ ]) ++ [
          "--enable-rtsp"
          "--disable-ftp"
          "--disable-file"
          "--disable-dict"
          "--disable-telnet"
          "--disable-tftp"
          "--disable-smb"
          "--disable-gopher"
          "--disable-imap"
          "--disable-pop3"
          "--disable-smtp"
          "--disable-mqtt"
        ];
      });
in
{ pkgs ? import sources.nixpkgs { } }:

pkgs.mkShell {
  packages = with pkgs; [
    (curlRtsp pkgs)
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
    gcc
    gnumake
    python3
    proot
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
