# AGENTS.md

Guidance for people and tools working in this repository. Facts here come from
`README.md`, `meson.build`, `src/meson.build`, `clippy.toml`, `scripts/` and
`.github/workflows/`.

## Overview

Quickcast is a GNOME screen recorder (Rust, GTK4/libadwaita, GStreamer),
packaged as a Flatpak (`org.tunaos.Quickcast.json`). It is a fork of Kooha.
See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the code map and
[README.md](README.md) for user-facing behavior.

## Layout

- `src/`: Rust application (`src/recording/` holds the recording boundaries).
- `extension/`: GNOME Shell companion extension.
- `data/`, `po/`: app metadata, resources and translations.
- `scripts/`: local build and test helpers.
- `build-aux/`, `meson.build`, `org.tunaos.Quickcast.json`: build and packaging.

## Build and test

Prerequisites (from the README): the GNOME 50 SDK and Platform and the Rust
stable SDK extension, installed with Flatpak:

```sh
flatpak install --user flathub org.gnome.Sdk//50 org.gnome.Platform//50 org.freedesktop.Sdk.Extension.rust-stable//25.08
```

Then:

```sh
./scripts/build-local.sh      # produces Quickcast.flatpak
flatpak install --user --reinstall ./Quickcast.flatpak
./scripts/test-local.sh       # Xvfb + private D-Bus session
```

CI (`.github/workflows/ci.yml`) runs the same two scripts on every pull request.
It also runs `./scripts/test-unreleased-fixes.py`, which tests the scheduled
`unreleased-fixes.yml` check (needs only Python, git and network access).
The Meson tests defined in `src/meson.build` are `cargo-test`, `cargo-fmt`,
`cargo-clippy` and `cargo-clippy-temp-dir`.

The portal response decoders have a fuzz target in `fuzz/`, a local check that
needs a nightly toolchain and `cargo-fuzz`:
`cargo +nightly fuzz run portal_response -- -max_total_time=60`.

Mutation testing of `src/pipeline.rs` is a local check, not a CI job. Its setup and
command are in `.cargo/mutants.toml`.

## Lint rules

- `clippy.toml` disallows `std::env::temp_dir`. Use a private directory
  (for example `tempfile`) or allow it with a comment when the name is unique.
- `clippy::too_many_lines` is enforced with a threshold of 150 lines. Split a
  long function instead of raising the limit.
- `typos.toml` configures spell checking (excludes `po/*.po` and icon SVGs).
- Workflows are checked by `actions-security.yml` (lockfile verify and zizmor).
  Keep `.github/workflows/actions.lock` in sync with workflow changes.

- Format Rust code with `cargo fmt`. The Meson test `cargo-fmt` runs
  `cargo fmt --check` and fails on unformatted code. It needs the generated
  `src/config.rs` (created by `meson setup`); `mod config` has `#[rustfmt::skip]`,
  so the generated file itself is not checked.

## Conventions

- Recent commits use Conventional Commit style prefixes (`fix:`, `docs:`,
  `ci:`, `refactor:`), often with the PR number in parentheses.
- Never log screencast restore tokens or portal responses.
- Real portal selection, hardware A/V sync and per-app paste behavior need
  manual testing; CI covers synthetic recordings only.

## Working alongside Hive

This repository is worked by Hive, an automated agent fleet that claims
issues labelled `stage/010-actionable` + `approved-direction`. If you are
an agent that is not Hive, feed and unblock that pipeline rather than
running a parallel one. Canonical guidance:
<https://github.com/tuna-os/.github/blob/main/AGENTS.md#working-alongside-hive>

- Don't implement or open a PR covering a `stage/010-actionable` +
  `approved-direction` issue unless James explicitly directs you to;
  skip anything with a live `hive:claim`, `stage/020-claimed`, or
  `stage/030-pr-in-progress`.
- Shape Hive-ready issues (problem, evidence, scope, acceptance
  checklist) instead of writing parallel PRs, and never add
  `approved-direction` to your own filings — that is a human signal.
- An open PR covering an issue locks Hive out of it
  (`stage/040-covered-by-pr`), even if red or abandoned: land promptly
  or close it and release the issue. Resolve review threads promptly.
- Be CI-light: never re-run a full suite to check greenness (cancelled
  ≠ failed), don't push no-op branch updates, batch related changes.
- Label honestly (`epic` is never-claim; `stage/045-needs-decision`
  parks for a maintainer ruling) and don't strip Hive's `stage/*`,
  `agent/*`, or `hive/*` labels.
- Security-sensitive work (auth, crypto, canonicalisation,
  account-recovery, sec-check findings) stays human-gated: shape the
  issue, flag the risk, and stop.
