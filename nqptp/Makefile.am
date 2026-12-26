bin_PROGRAMS = nqptp
# general-utilities.c, nqptp-utilities.c, nqptp-clock-sources.c, nqptp-goodbye.c,
# nqptp-awakening.c, nqptp-control-port.c and debug.c are replaced by the Rust
# seam: the *_shim.c files forward to the aircrab-util staticlib, which also
# provides the debug.h logging symbols (tracing-subscriber backed).
nqptp_SOURCES = nqptp.c nqptp-message-handlers.c nqptp_goodbye_shim.c nqptp_awakening_shim.c nqptp_control_port_shim.c general_utilities_shim.c nqptp_utilities_shim.c nqptp_clock_sources_shim.c
man_MANS = nqptp.8

AM_CFLAGS = -fno-common -Wall -Wextra -pthread -DAIRCRAB_RUST_SEAM --include=config.h

# aircrab Rust seam, built with cargo from the monorepo rust/ workspace
RUST_WORKSPACE = $(top_srcdir)/../rust
RUST_LIB = $(RUST_WORKSPACE)/target/release/libaircrab_util.a
RUST_SRCS = $(RUST_WORKSPACE)/Cargo.toml \
  $(RUST_WORKSPACE)/Cargo.lock \
  $(RUST_WORKSPACE)/aircrab-util/Cargo.toml \
  $(RUST_WORKSPACE)/aircrab-util/src/lib.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/logging.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/nqptp_awakening.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/nqptp_clock_sources.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/nqptp_control_port.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/nqptp_goodbye.rs \
  $(RUST_WORKSPACE)/aircrab-util/src/nqptp_utilities.rs

BUILT_SOURCES = $(RUST_LIB)
CLEANFILES = $(RUST_LIB)
nqptp_LDADD = $(RUST_LIB) -lpthread -ldl -lm

# Always let cargo run (it no-ops fast when fresh) so a changed Cargo.lock or
# any workspace edit can never leave a stale staticlib behind; make relinks
# only when cargo actually rewrites the .a.
.PHONY: rust-lib-force gitversion-check
$(RUST_LIB): $(RUST_SRCS) rust-lib-force
	cd $(RUST_WORKSPACE) && @CARGO@ build --release --package aircrab-util


if USE_GIT_VERSION
## Check if the git version information has changed and rebuild gitversion.h if so
gitversion-check: 
	$(top_srcdir)/check-gitversion

BUILT_SOURCES += gitversion-check
CLEANFILES += gitversion-stamp gitversion.h
endif

install-exec-hook:
if BUILD_FOR_LINUX
# Note: 1. NQPTP runs as a dynamic user on systemd-based Linux.
#       2. Access to ports 319 and 320 is given via AmbientCapabilities in the service file.
# If you want to run NQPTP from the command line, e.g. for debugging, run it as root user.
# no installer for System V
if INSTALL_SYSTEMD_STARTUP
	[ -e $(DESTDIR)$(systemdsystemunitdir) ] || mkdir -p $(DESTDIR)$(systemdsystemunitdir)
# don't replace a service file if it already exists...
	[ -e $(DESTDIR)$(systemdsystemunitdir)/nqptp.service ] || cp nqptp.service $(DESTDIR)$(systemdsystemunitdir)
endif
endif

if BUILD_FOR_FREEBSD
# NQPTP runs as root on FreeBSD to access ports 319 and 320
if INSTALL_FREEBSD_STARTUP
	cp nqptp.freebsd /usr/local/etc/rc.d/nqptp
	chmod 555 /usr/local/etc/rc.d/nqptp
endif
endif

if BUILD_FOR_OPENBSD
# NQPTP starts as root on OpenBSD to access ports 319 and 320
# and drops privileges to the user shairport is running as.
endif
