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

The maintainer-approved listing state is as recorded above: the metainfo and
release date, the Quickcast screenshot, and the existing app ID
`org.tunaos.Quickcast`. No app-ID change is proposed.

The complete draft submission is in [`flatpark-submission/`](flatpark-submission/):
[upstream PR title and body](flatpark-submission/PR_DESCRIPTION.md),
[descriptor](flatpark-submission/registry/org.tunaos.Quickcast/flatpark.yml),
[manifest](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.yml),
[unpack script](flatpark-submission/registry/org.tunaos.Quickcast/apply_extra.sh),
[desktop entry](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.desktop),
[metainfo](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.metainfo.xml),
and [icon](flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.svg).

The only remaining step is for the maintainer to approve this draft text and
open the upstream PR from his account. Opening that PR as the app's maintainer
is the upstream approval; add its link to FlatPark's upstream-approvals table.
After FlatPark reviews and lists the app, update the README install section; if
FlatPark refuses or defers the listing, record the reason here.
