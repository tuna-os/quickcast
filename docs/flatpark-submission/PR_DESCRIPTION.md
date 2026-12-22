# feat(quickcast): add Quickcast, GNOME screen recorder (org.tunaos.Quickcast)

## What

Add Quickcast, a GNOME screen recorder, as `org.tunaos.Quickcast`.

## Packaging

The package uses Quickcast's official `v0.1.0` release asset,
[`quickcast-x86_64.tar.gz`](https://github.com/tuna-os/quickcast/releases/download/v0.1.0/quickcast-x86_64.tar.gz),
as install-time extra-data. Its SHA-256 is
`32cff333aaf4ccbfa95733eec8c1ce2642fe9c9f00808914c8495cbe59310688` and its
size is 1,042,834 bytes. The release contains the app tree; `apply_extra.sh`
unpacks it into the writable `/app/extra` directory. The manifest installs a
launcher at `/app/bin/quickcast`, which runs the binary from that extra-data
directory and adds its library and data directories to the relevant search
paths. The manifest uses GNOME Platform 51.

## Sandbox

The manifest grants IPC, Wayland and fallback X11, PulseAudio, access to all
devices for optional webcam capture, the videos folder for recordings, and
read-only `/run/udev` access for camera hotplug detection. It sets
`KOOHA_EXPERIMENTAL=window-recording` as in the upstream Flatpak manifest.

## Tested

`./scripts/check-flatpark-draft.sh` checks the v0.1.0 release tarball and
verifies that the manifest's `/app/extra` symlink targets, including the
Quickcast D-Bus service, exist in the extracted tree; it passed against the
published asset. This is a static layout check, not a package launch test.
Launching the installed FlatPark package and verifying D-Bus activation on
GNOME Platform 51 must be checked by hand before or during FlatPark review.

## Screenshots

The AppStream screenshot is the Quickcast UI published in the upstream
repository: `data/screenshots/quickcast.png` and
`data/screenshots/saved.png`.

## Flathub

Not checked for this draft.

## Prior requests

Refs [#123](https://github.com/tuna-os/quickcast/issues/123), the internal
listing-readiness issue.
FlatPark and other tracker requests have not been checked.

## Upstream approval

This PR is to be opened by the Quickcast maintainer. After it is created, add
its URL to FlatPark's `docs/reference/upstream-approvals.md` table as approval
by construction.
