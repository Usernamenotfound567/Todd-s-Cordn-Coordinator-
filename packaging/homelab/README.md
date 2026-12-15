# Cordn home server packages

These third-party sideload packages include the Cordn web console and coordinator runtime for x86-64 and ARM64. They are not official catalog entries. Use the console to create up to five coordinators, edit relay and retention settings, start or stop individual coordinators, and copy an nprofile to your client. The default relay is `wss://relay.contextvm.org`; the server also publishes its profile and relay list to discovery relays by default.

Verify the downloaded file against `SHA256SUMS.txt` before installing.

## YunoHost 12.1.17 or newer

Run as administrator, using the local archive path:

```sh
yunohost app install /absolute/path/cordn-0.5.20-yunohost.tar.gz
```

Choose the HTTPS domain and path (default `/cordn`). Launch Cordn from the YunoHost portal. Keep the app permission restricted to trusted administrators: anyone with access can control all coordinators. The service runs as `cordn` behind nginx on a private Unix socket, with no additional listening port. The default data directory is `/home/yunohost.app/cordn`. A full platform backup temporarily stops the console to snapshot the registry and databases, then restarts it if it was active. Restore to an empty data directory on the same architecture. The earlier unpublished headless build lacks domain settings; use a fresh installation rather than an in-place YunoHost upgrade from that build.

## StartOS 0.4.3

Use **Sideload Service** with `cordn-0.5.20.s9pk`, review the package and start Cordn. Open **Actions → Show console key**, then **Launch UI**. Enter the key on the trusted HTTPS or onion address. Do not forward port 8080. **Lock console** clears the browser's in-memory credential. The key is separate from your Nostr identities. This package has a local build signature, not a Start9 registry endorsement or a persistent publisher signature. CI uses a fresh build key per run. Stop the service before taking a volume backup. The service health check reports console availability, not relay delivery.

## Storage and builds

Fresh installations start empty. Create a coordinator or choose **Import / Export** to transfer an encrypted desktop, CLI or Android setup. All imported instances stay stopped. Stop all instances before export. A backup passphrase is sent to the console server for processing: use only a trusted encrypted connection. The server keeps private plaintext identity files in `instances/<id>/` and StartOS keeps the separate admin credential in `admin.token`. Protect all copies, including platform backups. Never run two copies of a restored identity. A coordinator running when the service shuts down resumes at its next start.

For local builds, supply `target/homelab/cordn-amd64` and `target/homelab/cordn-arm64` using `packaging/homelab/web/target/release/cordn-web-admin` from `cargo build --release --locked --manifest-path packaging/homelab/web/Cargo.toml` on the respective Debian 12 hosts. On an AMD64 builder with Node 22, Python 3.11+, curl, jq, SQLite, squashfs-tools, qemu-user-static and the ARM64 glibc/libgcc cross libraries, run:

```sh
ARM_SYSROOT=/usr/aarch64-linux-gnu bash packaging/homelab/build.sh
```

The script checks pinned Debian layers and Start CLI, packs both architectures, compares extracted executables, tests startup and identity continuity under QEMU, and exercises the YunoHost backup scripts with local helper stand-ins. Outputs are under `target/homelab`. The private StartOS build key stays in the ignored `target/.startos/` directory. Neither the key nor the intermediate binaries are release assets.
