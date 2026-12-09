This is the MPL-2.0 source of SeaDve/gsettings-macro 0.2.3, obtained from its
published crates.io archive. The only code/dependency change is updating
quick-xml from 0.39 to 0.41 to address the XML parser advisories reported by the
release audit. The macro parses this repository's GSettings schema at build time.
The original LICENSE and README are retained. Remove this patch when an upstream
release supports the fixed parser.

Second change: the `proc-macro-error2` dependency (unmaintained, RUSTSEC-2026-0173)
is removed. Diagnostics now use `syn::Error` collected and emitted as
`compile_error!`. `emit_warning!` has no stable equivalent, so the
"only supports a single schema" warning is now an error.

Tracked in https://github.com/tuna-os/quickcast/issues/63 — check that issue
(or crates.io for a gsettings-macro release depending on quick-xml >= 0.41)
before assuming this patch is still needed.
