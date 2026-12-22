#!/bin/sh
set -eu

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH='' cd -- "$script_dir/.." && pwd)
manifest="$repo_root/docs/flatpark-submission/registry/org.tunaos.Quickcast/org.tunaos.Quickcast.yml"
url=https://github.com/tuna-os/quickcast/releases/download/v0.1.0/quickcast-x86_64.tar.gz

if [ "$#" -gt 1 ]; then
  echo "usage: $0 [quickcast-x86_64.tar.gz]" >&2
  exit 2
fi

expected_sha=$(awk '/^[[:space:]]+sha256:/ { print $2; exit }' "$manifest")
expected_size=$(awk '/^[[:space:]]+size:/ { print $2; exit }' "$manifest")
if [ -z "$expected_sha" ] || [ -z "$expected_size" ]; then
  echo "missing tarball checksum or size in FlatPark manifest" >&2
  exit 1
fi

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT HUP INT TERM

if [ "$#" -eq 1 ]; then
  archive=$1
  if [ ! -f "$archive" ]; then
    echo "tarball not found: $archive" >&2
    exit 1
  fi
else
  archive="$tmp_dir/quickcast-x86_64.tar.gz"
  curl --fail --location --silent --show-error --output "$archive" "$url"
fi

actual_sha=$(sha256sum "$archive" | awk '{ print $1 }')
actual_size=$(wc -c < "$archive" | tr -d '[:space:]')
if [ "$actual_sha" != "$expected_sha" ]; then
  echo "tarball SHA-256 mismatch: expected $expected_sha, got $actual_sha" >&2
  exit 1
fi
if [ "$actual_size" != "$expected_size" ]; then
  echo "tarball size mismatch: expected $expected_size, got $actual_size" >&2
  exit 1
fi

extract_dir="$tmp_dir/extracted"
mkdir "$extract_dir"
tar -xzf "$archive" -C "$extract_dir"

for required in \
  share/quickcast/resources.gresource \
  bin/quickcast \
  share/glib-2.0/schemas/gschemas.compiled \
  share/dbus-1/services/org.tunaos.Quickcast.service
do
  if [ ! -e "$extract_dir/$required" ]; then
    echo "required release file is missing: $required" >&2
    exit 1
  fi
done

if ! grep -Fqx 'Exec=/app/bin/quickcast --gapplication-service' \
  "$extract_dir/share/dbus-1/services/org.tunaos.Quickcast.service"; then
  echo "Quickcast D-Bus service does not launch the packaged application" >&2
  exit 1
fi

# Flatpak exports the service when the package is built, before the extra-data
# exists, so the draft carries a copy. It must match the release.
if ! cmp -s "$(dirname "$manifest")/org.tunaos.Quickcast.service" \
  "$extract_dir/share/dbus-1/services/org.tunaos.Quickcast.service"; then
  echo "the draft's D-Bus service differs from the one in the release" >&2
  exit 1
fi
if ! grep -Fq '/app/share/dbus-1/services/org.tunaos.Quickcast.service' "$manifest"; then
  echo "FlatPark manifest does not install the Quickcast D-Bus service" >&2
  exit 1
fi

symlink_count=$(awk '$2 == "ln" && $3 == "-s" { count++ } END { print count + 0 }' "$manifest")
if [ "$symlink_count" -eq 0 ]; then
  echo "FlatPark manifest contains no symlink targets to verify" >&2
  exit 1
fi

awk '$2 == "ln" && $3 == "-s" { print $4 }' "$manifest" |
while IFS= read -r target; do
  case "$target" in
    /app/extra/*) target_path="$extract_dir/${target#/app/extra/}" ;;
    *)
      echo "unexpected symlink target outside /app/extra: $target" >&2
      exit 1
      ;;
  esac
  if [ ! -e "$target_path" ]; then
    echo "symlink target is missing from the release tarball: $target" >&2
    exit 1
  fi
done

echo "FlatPark release tarball and manifest symlink targets are valid."
