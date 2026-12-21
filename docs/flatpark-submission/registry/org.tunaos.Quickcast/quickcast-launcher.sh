#!/bin/sh
set -eu

extra_root=/app/extra

export LD_LIBRARY_PATH="$extra_root/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if [ -n "${XDG_DATA_DIRS:-}" ]; then
  export XDG_DATA_DIRS="$extra_root/share:$XDG_DATA_DIRS"
else
  export XDG_DATA_DIRS="$extra_root/share:/app/share:/usr/share"
fi

exec "$extra_root/bin/quickcast" "$@"
