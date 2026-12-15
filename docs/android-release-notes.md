## Todd's Coordinator 0.5.20

### Encrypted setup backups

- Use **Import / Export** to move names, configuration, private identities and SQLite databases. Initialize and stop all coordinators before exporting.
- Imports add new, stopped instances. The entire backup must fit within five slots, including existing instances. Nothing is merged or replaced.
- Anyone with the backup and passphrase controls those identities and data. Keep them separate. Do not run the same identity on two devices at once.
- Schedules, recovery preferences, permissions and logs stay local. Verify the backup before retiring the source device.

### Android

- Imported identities are protected with fresh device-local Android Keystore keys. Choose a new local document for export. An interrupted provider copy may leave an incomplete file.
- Android APKs are provided for **arm64** and **armv7**.

### Linux server

- The YunoHost v2 archive and StartOS 0.4.3 `.s9pk` each include a web console for x86-64 and ARM64. Open Cordn from the YunoHost admin portal, or use **Actions → Show console key** and **Launch UI** in StartOS. Create and manage up to five coordinators or transfer an encrypted setup. These are sideload packages, not catalog listings.
- ARM64 Debian package installs the `cordn-server` binary, systemd unit, and environment configuration. Configure `/etc/cordn/cordn.env` before starting the service.

### Linux desktop

- Desktop GUI packages are available as DEB and RPM for x86_64 and arm64.
- Close the GUI to use `cordn-coordinator backup export --output FILE`, `backup inspect FILE` or `backup import FILE`. The desktop identity file is private but not encrypted at rest.
- On Linux with NVIDIA detected, WebKitGTK DMA-BUF rendering is disabled by default. An explicit `WEBKIT_DISABLE_DMABUF_RENDERER` value takes precedence.

### Important limitations

Reliability is not a guarantee of uninterrupted operation. Power restrictions, force-stop, network conditions and relay availability can prevent delivery or automatic restart. Scheduled restarts may be delayed by the operating system. A Stop request that cannot be saved because of a storage error must be retried after resolving that error. The cause of the previously reported long-running messaging interruption has not been established.

Existing subscription queues and backlog fetches are not memory-bounded. A very large backlog or slow consumer can increase memory usage; this release does not silently drop messages to enforce a limit.

### Install / update

Install over the existing app; **do not uninstall or clear app data** unless you intend to reset identity and state. Choose the APK for the device architecture, or install the matching Linux package. Review the server service configuration before enabling it.

Signing-certificate SHA-256: `80f84f7d629664ebeca758e31b8a1e712c10d89f6efebec4dca2bb37ef0997d2`.
