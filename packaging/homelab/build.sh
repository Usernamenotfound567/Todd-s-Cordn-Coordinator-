#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
work=$root/target/homelab
version=$(jq -er .version apps/cordn-coordinator/package.json)
mkdir -p "$work"
python3 packaging/homelab/assemble.py "$work"
(
    cd packaging/homelab/startos
    npm ci --ignore-scripts --no-audit --no-fund
    node_modules/.bin/tsc --noEmit
    node_modules/.bin/ncc build index.ts -o "$work/javascript"
)
cd "$work"
cli=./start-cli
if [[ ! -f $cli ]]; then
    curl --retry 3 -fsSL https://github.com/Start9Labs/start-technologies/releases/download/start-cli/v3.0.0/start-cli_x86_64-linux -o "$cli"
fi
echo '289c76f8d6c6917774d7835befc2d1d6d10b7ca455b0fbc26f6467d4bda086f6  start-cli' | sha256sum -c -
chmod +x "$cli"
umask 077
mkdir -p ../.startos
if [[ ! -e ../.startos/build.key.pem ]]; then
    "$cli" --id-key-path "$PWD/../.startos/build.key.pem" init-key
fi
umask 022
pkg="cordn-$version.s9pk"
"$cli" s9pk pack -o "$pkg"
"$cli" s9pk inspect "$pkg" manifest | jq -e --arg v "$version:1" '
    .id == "cordn" and .version == $v and .volumes == ["data"] and
    .images.cordn.source == "packed" and (.images.cordn.arch | sort) == ["aarch64", "x86_64"]'
"$cli" s9pk inspect "$pkg" commitment
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar -xzf "cordn-$version-yunohost.tar.gz" -C "$tmp"
for platform in x86_64 aarch64; do
    arch=amd64
    if [[ $platform == aarch64 ]]; then arch=arm64; fi
    "$cli" s9pk inspect "$pkg" cat "images/$platform/cordn.squashfs" > "$tmp/image.sqfs"
    unsquashfs -cat "$tmp/image.sqfs" usr/local/bin/cordn-web-admin | cmp - "cordn-$arch"
    unsquashfs -cat "$tmp/image.sqfs" usr/local/bin/run.sh | cmp - "$root/packaging/homelab/run.sh"
    cmp "cordn-$arch" "$tmp/cordn_ynh/bin/cordn-$arch"
done
for f in "$tmp"/cordn_ynh/scripts/*; do bash -n "$f"; done
sh -n "$tmp/cordn_ynh/bin/run.sh"
python3 "$root/packaging/homelab/smoke.py" "$tmp/cordn_ynh/bin"
bash "$root/packaging/homelab/test-backup.sh" "$tmp"
sha256sum "$pkg" "cordn-$version-yunohost.tar.gz" > SHA256SUMS.txt
sha256sum -c SHA256SUMS.txt
