#!/bin/sh
# Make the data folder writable by the bot, then run it as that user instead of root.
# PUID and PGID choose the user and group, so files in /data match an account on the host.
set -e

PUID="${PUID:-1000}"
PGID="${PGID:-1000}"
DATA_DIR="$(dirname "${STORYPATH_DB:-/data/storypath.db}")"

if [ "$(id -u)" = "0" ]; then
    mkdir -p "$DATA_DIR"
    chown -R "$PUID:$PGID" "$DATA_DIR"
    exec setpriv --reuid="$PUID" --regid="$PGID" --clear-groups "$@"
fi

exec "$@"
