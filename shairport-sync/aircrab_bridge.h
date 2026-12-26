#ifndef AIRCRAB_BRIDGE_H
#define AIRCRAB_BRIDGE_H

/* Seam between the C tree and the Rust (clap) CLI parser in rust/, linked in as
   libaircrab_cli.a (see Makefile.am). Returns an exit code and sets *should_exit
   when main() must exit immediately (help/version/parse error). */
int aircrab_parse_options(int argc, char **argv, int *should_exit);

/* Raw CLI values recorded by the seam, re-applied by parse_options() after the
   config file is loaded so the command line keeps precedence over the file. */
extern char *aircrab_cli_raw_name;
extern int aircrab_cli_port;
extern int aircrab_cli_port_set;
extern char *aircrab_cli_output;

/* Logging seam (from libaircrab_util.a): runtime log format preset and
   journald backend selection. */
int aircrab_set_log_format(const char *name);
void aircrab_set_log_systemd(void);
/* Explicitly install the logging subscriber. Call once after CLI parsing
   and before any log output, so the backend reflects CLI settings. */
void aircrab_init_logging(void);

#endif
