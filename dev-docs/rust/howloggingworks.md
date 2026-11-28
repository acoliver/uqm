# Logging

The Rust entry point initializes one tracing subscriber through
`mainloop::logging`. `--logfile` redirects stderr once in the platform crate,
so tracing, log records and process stderr share the same file. Runtime bridge
diagnostics use the ordinary debug filter; there is no separate bridge log.
Repository consumers of that file were limited to this document and ignore
rules. Service workers stop before observer finalization and the final stderr
flush. A finalization or flush error makes the executable return failure.

Automation writes structured trace records into its output directory. Inspect
those records with the native run result when diagnosing failed assertions;
an internal draw-surface capture alone does not establish what the window showed.
