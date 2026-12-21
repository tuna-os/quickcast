#!/bin/sh
set -eu

extra_root="${EXTRA_ROOT:-/app/extra}"
cd "$extra_root"

archive=quickcast-x86_64.tar.gz
if [ ! -f "$archive" ]; then
  echo "missing extra-data: $archive" >&2
  exit 1
fi

bsdtar --no-same-owner -xf "$archive" -C .

if [ ! -x bin/quickcast ]; then
  echo "quickcast binary not found in the release tarball" >&2
  exit 1
fi

rm -f "$archive"
