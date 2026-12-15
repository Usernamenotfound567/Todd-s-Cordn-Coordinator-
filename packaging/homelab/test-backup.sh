#!/usr/bin/env bash
# Exercise the packaged scripts with local stand-ins for YunoHost and systemd.
set -euo pipefail
cd "$1"
app=$(id -un)
domain=example.test
data_dir=$PWD/source
install_dir=$PWD/install
mkdir source destination backup
ln -s cordn_ynh settings
mkdir -p source/instances/default
printf '[{"id":"default","name":"Test","createdAt":1}]' > source/instances.json
printf '{"private_key_hex":"%064d"}' 1 > source/instances/default/cordn-identity.json
printf 'CORDN_MAX_AGE_DAYS=60\n' > source/.env
sqlite3 source/instances/default/cordn.sqlite 'CREATE TABLE sample(x); INSERT INTO sample VALUES (42);'
cd backup
ynh_backup() { :; }
ynh_restore() { :; }
ynh_app_setting_get() { echo 0; }
ynh_die() { echo "$*" >&2; exit 1; }
systemctl() { :; }
yunohost() { :; }
ynh_systemctl() { :; }
# Local test accounts need not have a same-name group.
chown() { :; }
source <(sed '/^source \/usr\/share\/yunohost\/helpers$/d' ../settings/scripts/backup)
data_dir=$1/destination
source <(sed '/^source \/usr\/share\/yunohost\/helpers$/d' ../settings/scripts/restore)
cmp ../source/instances.json ../destination/instances.json
cmp ../source/instances/default/cordn-identity.json ../destination/instances/default/cordn-identity.json
cmp ../source/.env ../destination/.env
test "$(sqlite3 -readonly ../destination/instances/default/cordn.sqlite 'SELECT x FROM sample')" = 42
if (source <(sed '/^source \/usr\/share\/yunohost\/helpers$/d' ../settings/scripts/restore)) 2>/dev/null; then
    echo 'Restore into populated data directory should have failed' >&2
    exit 1
fi
echo 'Verified YunoHost backup, restore and overwrite refusal'
