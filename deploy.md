# Deploying Monterrey

For **desktop installers**, see the [release instructions](desktop/README.md#github-desktop-releases).
The desktop app can read local files without a server.

## Server

Copy `.env.example` to `.env`, set `BOOKS_DIR` to your library, and run `make up`.
Open <http://localhost:8080> to create the first administrator unless you configured one in `.env`.
Run `docker compose logs -f` to follow startup.

The default Compose setup mounts the library read-only and stores the database,
covers, and cache in `./data`. The server makes periodic SQLite backups under
`data/backups/`. Copy backups to a separate location before changing your deployment.
See the environment example for retention, additional libraries, and optional uploads.

Devices on the same network can discover the server over mDNS. If discovery is
unavailable, enter the server's LAN address and port. When deploying outside your
LAN, use HTTPS and set `MONTERREY_PUBLIC_URL` to the public URL.

The repository has example configuration for the optional
[VPS](vps.env.example), [Raspberry Pi](pi.env.example), and [mobile deployment](deploy.env.example)
helpers. Keep the copied environment files and their credentials private.
