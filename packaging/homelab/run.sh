#!/bin/sh
set -eu
umask 077
cd "${CORDN_DATA_DIR:-/data}"
if [ "$(id -u)" = 0 ] && [ "$PWD" = /data ]; then
    chown 10001:10001 /data
    chmod 0700 /data
    exec setpriv --reuid=10001 --regid=10001 --clear-groups --no-new-privs /usr/local/bin/run.sh
fi
if [ ! -e identity.hex ]; then
    if [ -e cordn.sqlite ] || [ -e cordn.sqlite-wal ]; then
        echo 'Missing identity for existing database; restore the original key.' >&2
        exit 1
    fi
    tmp=$(mktemp .identity.XXXXXXXX)
    trap 'rm -f "$tmp"' EXIT
    od -An -N32 -tx1 /dev/urandom | tr -d ' \n' > "$tmp"
    [ "$(wc -c < "$tmp")" -eq 64 ]
    ln "$tmp" identity.hex
    rm -f "$tmp"
    trap - EXIT
fi
CORDN_SERVER_PRIVATE_KEY=$(cat identity.hex)
case "$CORDN_SERVER_PRIVATE_KEY" in
    *[!a-fA-F0-9]*|'') echo 'Invalid identity; refusing to replace it.' >&2; exit 1 ;;
esac
[ "${#CORDN_SERVER_PRIVATE_KEY}" -eq 64 ] || exit 1
export CORDN_SERVER_PRIVATE_KEY
export CORDN_STORAGE_BACKEND=sqlite CORDN_SQLITE_PATH="$PWD/cordn.sqlite"
exec "${CORDN_BIN:-/usr/local/bin/cordn-server}"
