# Cordn home server packages

These are headless, third-party sideload packages for one coordinator, not official catalog entries. Each contains Debian 12 compatible x86-64 and ARM64 builds. No port forwarding, domain, account or web interface is required. Read the public key and nprofile from the service logs, then configure your client. The default relay is `wss://relay.contextvm.org`; the server also publishes its profile and relay list to discovery relays by default.

Verify the downloaded file against `SHA256SUMS.txt` before installing.

## YunoHost 12.1.17 or newer

Run as administrator, using the local archive path:

```sh
yunohost app install /absolute/path/cordn-0.5.20-yunohost.tar.gz
journalctl -u cordn -n 80
```

Use YunoHost's service controls and app backup/restore. The service runs as `cordn`. The default data directory is `/home/yunohost.app/cordn`. An optional `.env` there can override relay URLs and retention. The packaged launcher owns identity and storage settings. Private key and configuration files must be readable only by the service account. The backup script takes an online SQLite snapshot. Restore to an empty data directory on the same architecture.

## StartOS 0.4.3

Use **Sideload Service** with `cordn-0.5.20.s9pk`, review the package and start Cordn. This package has a local build signature, not a Start9 registry endorsement or a persistent publisher signature. CI uses a fresh build key per run. The `data` volume holds the identity and SQLite files. Stop the service before taking a volume backup. Health checks report local process and storage availability, not relay delivery.

## Storage and builds

Both packages keep `identity.hex` and `cordn.sqlite` together. The identity is a private plaintext file, not an encrypted GUI setup archive. Protect all copies, including platform backups. Never run two copies of a restored identity. A missing identity next to an existing database blocks startup rather than silently creating a new one.

For local builds, supply `target/homelab/cordn-amd64` and `target/homelab/cordn-arm64` from `cargo build --release --locked --features server -p cordn-server` on the respective Debian 12 hosts. On an AMD64 builder with Node 22, Python 3.11+, curl, jq, SQLite, squashfs-tools, qemu-user-static and the ARM64 glibc/libgcc cross libraries, run:

```sh
ARM_SYSROOT=/usr/aarch64-linux-gnu bash packaging/homelab/build.sh
```

The script checks pinned Debian layers and Start CLI, packs both architectures, compares extracted executables, tests startup and identity continuity under QEMU, and exercises the YunoHost backup scripts with local helper stand-ins. Outputs are under `target/homelab`. The private StartOS build key stays in the ignored `target/.startos/` directory. Neither the key nor the intermediate binaries are release assets.
