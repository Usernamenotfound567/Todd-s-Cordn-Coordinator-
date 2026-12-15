This is an outbound-only service. Find the public key and nprofile in the Cordn service journal. No domain or inbound port is needed.

The service stores its private identity in `__DATA_DIR__/identity.hex` and its database in `__DATA_DIR__/cordn.sqlite`. Protect the backups as private keys. Do not run a restored copy while the source is running.
