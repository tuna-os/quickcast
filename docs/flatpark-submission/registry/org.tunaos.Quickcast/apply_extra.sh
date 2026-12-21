#!/bin/sh
set -eu

extra_root="${EXTRA_ROOT:-/app/extra}"
cd "$extra_root"

archive=quickcast-x86_64.tar.gz
[ -f "$archive" ] || {
  echo "missing extra-data: $archive" >&2
  exit 1
}

rm -rf stage
mkdir stage
bsdtar --no-same-owner -xf "$archive" -C stage

[ -x stage/bin/quickcast ] || {
  echo "quickcast binary not found in the release tarball" >&2
  exit 1
}

cp -a stage/. /app/
rm -rf stage "$archive"
