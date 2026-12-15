# Encrypted setup backups

Anyone with the backup and passphrase can control all included identities and read the stored data. Use a long, unique passphrase. Keep it separate from the file. There is no passphrase recovery.

Initialize every coordinator, then stop them all and wait for shutdown. In **Import / Export**, choose export, enter the passphrase twice and select a new file. A coordinator missing its identity, configuration or database prevents the whole export. Keep the originals until you have checked the backup.

To restore, choose import, enter the passphrase, select the backup and review the verified names and capacity before confirming. The whole batch must fit within five coordinators, including any existing default coordinator. Each imported instance gets a fresh local ID and a distinct display name. All start stopped. Nothing is merged. Do not run two copies of the same identity concurrently.

On Linux, close the GUI before using the same executable in a terminal:

```sh
cordn-coordinator backup export --output setup.age
cordn-coordinator backup inspect setup.age
cordn-coordinator backup import setup.age
```

The CLI prompts without echo and requires `yes` for import. It uses the GUI's local data directory. No passphrase flags or environment variables are supported.

## Contents and limits

Format 1 is passphrase-encrypted age containing a gzip-compressed tar. It includes names, coordinator configuration, private identity keys and consistent SQLite snapshots. Schedules, recovery preferences, alarms, permissions, logs and live state are not transferred. Android decrypts source identities locally and protects imports with fresh device-local Keystore keys. Desktop identities are stored as unencrypted private files (Unix mode `0600`).

Allow extra private storage for snapshots or staging. Each database must be smaller than 8 GiB, and total record contents cannot exceed 16 GiB. The Android system picker requires a local, empty, seekable destination. Android document providers may expose an empty or incomplete file if interrupted during the final copy. Inspect the finished backup before relying on it.

## Release checks

Before tagging, test both directions with disposable identities on desktop and Android, including an active worker, a cancelled preview, insufficient capacity, and failed destination writes. Check that public keys, stored rows and configuration survive; existing instances are unchanged; and imported coordinators stay stopped after restart. Run CI and the non-publishing Release workflow on the same commit. Compare the seven packages and SHA256SUMS.txt against the v0.5.19 matrix, check architectures, package versions, APK signatures and all digests. Never use a public tag as a validation run.
