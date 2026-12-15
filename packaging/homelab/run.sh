#!/bin/sh
set -eu
umask 077
cd "${CORDN_DATA_DIR:-/data}"
if [ "$(id -u)" = 0 ] && [ "$PWD" = /data ]; then
    chown 10001:10001 /data
    chmod 0700 /data
    exec setpriv --reuid=10001 --regid=10001 --clear-groups --no-new-privs /usr/local/bin/run.sh
fi
if [ -z "${CORDN_WEB_SOCKET:-}" ]; then
    export CORDN_WEB_BIND="${CORDN_WEB_BIND:-0.0.0.0:8080}"
fi
exec "${CORDN_BIN:-/usr/local/bin/cordn-web-admin}"
