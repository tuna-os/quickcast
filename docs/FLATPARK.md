# FlatPark listing readiness

Tracking: [#123](https://github.com/tuna-os/quickcast/issues/123). Quickcast is
not listed on [FlatPark](https://flatpark.org) yet; the README install section
stays on build-from-source / release bundle until the listing is live.

| Area | Requirement | State |
|---|---|---|
| App ID | Stable reverse-DNS ID | `org.tunaos.Quickcast`. Do not rename: it orphans installs and settings (maintainer decision only). |
| Metainfo | Valid AppStream file with accurate releases, URLs, developer | `data/io.github.seadve.Kooha.metainfo.xml.in.in` installs as `org.tunaos.Quickcast.metainfo.xml`; release `0.1.0` dated `2026-12-05`, URLs and developer set. Ready. |
| Screenshots | At least one `default` screenshot of the Quickcast UI | `data/screenshots/quickcast.png`, linked by raw GitHub URL. Ready. Optional: recapture without the development-profile headerbar stripes. |
| Icon | `<id>.svg` | `data/icons/io.github.seadve.Kooha.svg` installs as `org.tunaos.Quickcast.svg` (plus the symbolic icon). Ready. |
| Release asset | Per-arch `/app` tarball and `.sha256` on the tag release | `publish-flatpak.yml` attaches `quickcast-x86_64.tar.gz` and its `.sha256` (`app-tarball: quickcast`). Ready. |
| Architectures | `build.arches` matches published assets | `x86_64` only. Built on `org.gnome.Platform//50`; check tarball compatibility if FlatPark targets a newer runtime. |
| README | Accurate pre-listing install and old-remote guidance | Accurate; update once the listing is live. |

## Human step remaining

The issue ruling approves the metainfo, screenshot, and existing app ID
`org.tunaos.Quickcast` as recorded above; no app-ID change is proposed. This
does not approve the listing itself. The submission below is a draft awaiting
maintainer review.

The complete draft submission is in [`flatpark-submission/`](flatpark-submission/):
[upstream PR title and body](flatpark-submission/PR_DESCRIPTION.md),
[descriptor](flatpark-submission/registry/org.tunaos.Quickcast/flatpark.yml),
[manifest](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.yml),
[unpack script](flatpark-submission/registry/org.tunaos.Quickcast/apply_extra.sh),
[launcher](flatpark-submission/registry/org.tunaos.Quickcast/quickcast-launcher.sh),
[desktop entry](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.desktop),
[metainfo](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.metainfo.xml),
and [icon](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.svg).

The next step is for the maintainer to review and approve the exact draft text,
then open the upstream PR from his account. The unpack and launch path has not
been tested with `flatpak-builder` or a FlatPark install, and compatibility
with GNOME Platform 51 remains unverified. After FlatPark reviews and lists
the app, update the README install section; if FlatPark refuses or defers the
listing, record the reason here.

## Package validation

Run `./scripts/check-flatpark-draft.sh` to validate the v0.1.0 release
tarball's checksum, size, required files, and the manifest symlink targets
against the extracted tree, including the D-Bus service. The manifest exports
the service directory from the extra-data tree so D-Bus activation can find it.
This checks the symlink layout statically; it does not launch the application.
Launching the installed FlatPark package and verifying D-Bus activation on
GNOME Platform 51 must be verified by hand before or during FlatPark review.
