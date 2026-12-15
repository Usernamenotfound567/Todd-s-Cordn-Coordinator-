Open Cordn in the YunoHost portal. Keep this app restricted to trusted administrators: every authorized user can manage all coordinators. The web console runs behind nginx using a local socket. No additional port is required.

Create a coordinator or use **Import / Export** to restore an encrypted setup. Start the coordinator and share its public nprofile with clients. Protect `__DATA_DIR__/instances/` and platform backups as private keys. Do not run a restored copy while the source is running.
