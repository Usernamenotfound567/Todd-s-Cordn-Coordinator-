# Cordn Coordinator

Start the service and read its logs for the public key and nprofile. Add that nprofile to your client. Cordn connects outbound to `wss://relay.contextvm.org` and uses discovery relays. There is no web UI or inbound port.

Back up the data volume with the service stopped. It contains the private signing identity and SQLite database. Keep backups confidential. Stop the original before starting a restored copy. Local health does not prove message delivery.
