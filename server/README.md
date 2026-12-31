# tlumach-server

Sync server for the Tlumach desktop app.

## Run with Docker

Needs Linux, Docker and 1 GB RAM.

### With a domain

Point a DNS record at the machine and open ports 80 and 443. Caddy gets the TLS certificate.

```sh
cd server/selfhost
cp .env.example .env        # TLUMACH_HOST=sync.example.com
docker compose build
docker compose run --rm server init --public-host sync.example.com --admin NAME
docker compose up -d
```

### With Tailscale

Put every team member on the same tailnet with MagicDNS and HTTPS certificates on. The host is the machine's Tailscale name.

```sh
cd server/selfhost
cp .env.example .env        # TLUMACH_HOST=box.tailnet.ts.net
docker compose build
docker compose run --rm server init --public-host box.tailnet.ts.net --admin NAME
docker compose up -d server
tailscale serve --bg 8080
```

`init` runs once and prints the Admin's connect key once. Give it to the Admin privately: whoever has a key works as that person. The Admin cannot be removed or demoted.

## Replace a lost key

When nobody in the app can issue one. The old key stops at once.

```sh
docker compose exec server tlumach-server new-key NAME
```

## Update

Pull the repository, then in `server/selfhost`:

```sh
docker compose build
docker compose up -d          # Tailscale: docker compose up -d server
```

## Back up

The volume `tlumach_data` holds `tlumach.db`, `server.secret` and `blobs/`. Without `server.secret` every connect key stops working.

```sh
docker compose stop server
docker run --rm -v tlumach_data:/data:ro -v "$PWD":/backup debian:trixie-slim tar -czf "/backup/tlumach-$(date +%F).tar.gz" -C /data .
docker compose start server
```

## Run without Docker

Needs Linux, Rust 1.100+, systemd and Caddy 2.10+. Data folder: `--data`, else `$TLUMACH_DATA`, else the current folder.

1. Build and create the user:

   ```sh
   cd server
   cargo build --release
   sudo cp target/release/tlumach-server /usr/local/bin/
   sudo useradd --system --home /var/lib/tlumach --create-home tlumach
   sudo -u tlumach tlumach-server init --data /var/lib/tlumach --public-host sync.example.com --admin NAME
   ```

2. Save `/etc/systemd/system/tlumach-server.service`:

   ```ini
   [Unit]
   Description=Tlumach sync server
   After=network.target

   [Service]
   User=tlumach
   UMask=0077
   Environment=TLUMACH_DATA=/var/lib/tlumach
   ExecStart=/usr/local/bin/tlumach-server serve --listen 127.0.0.1:8080
   Restart=on-failure
   NoNewPrivileges=true
   ProtectSystem=strict
   ProtectHome=true
   PrivateTmp=true
   ReadWritePaths=/var/lib/tlumach

   [Install]
   WantedBy=multi-user.target
   ```

3. Start it:

   ```sh
   sudo systemctl daemon-reload
   sudo systemctl enable --now tlumach-server
   ```

4. Add the Caddy site block:

   ```caddyfile
   sync.example.com {
   	tls {
   		protocols tls1.3
   		curves x25519mlkem768
   		key_type p384
   	}
   	request_body {
   		max_size 200MiB
   	}
   	reverse_proxy 127.0.0.1:8080
   }
   ```

Lost key:

```sh
sudo -u tlumach tlumach-server new-key --data /var/lib/tlumach NAME
```

Back up `server.secret`, `blobs/` and a database copy made by SQLite (a plain copy of `tlumach.db` can miss recent writes):

```sh
sudo -u tlumach sqlite3 /var/lib/tlumach/tlumach.db ".backup /var/lib/tlumach/backup.db"
```

## Roles

Top down. A person manages only people below their own role.

- **Admin**: one person, set by `init --admin`; cannot be removed or demoted. All projects.
- **Lead**: made Lead by the Admin. All projects, without membership.
- **Editor, Translator**: project members. Only the projects they are added to.

| Action | Effect | Who |
|---|---|---|
| Invite | Adds a person by name as Editor or Translator; someone already in the project keeps their role; an unknown name creates a person. Returns their connect key, the same in every project. | Admin, Lead |
| Change role | Editor or Translator | Admin, Lead |
| New key | Issues a new key; the old one stops at once | Admin, Lead |
| Remove from project | Stops syncing the project; their work stays | Admin, Lead |
| Make Lead, Remove Lead | A Lead works in all projects, creates projects, manages Editors and Translators | Admin |
| Remove from server | Leaves all projects; the key stops working | Admin, Lead |

## What each role may do in a project

The server checks every change against this table. Pre-translate and Replace all reach it as ordinary row edits, so only the app limits them to the roles below.

| Action | Admin | Lead | Editor | Translator |
|---|---|---|---|---|
| Files (add, update, delete), moving others' work to its rows in a new version of a file, project settings, ignored words, rules turned off | yes | yes | no | no |
| Hide rows, Pre-translate, Upload translations | yes | yes | no | no |
| Approve or take approval off, Replace all | yes | yes | yes | no |
| Edit or delete a term | yes | yes | yes | no |
| Add a term | yes | yes | yes | yes |
| Save a translation, write comments | yes | yes | yes | yes |
| Delete someone else's comment | yes | yes | no | no |

Anyone deletes their own last comment. A thread is resolved up to the comment that was its last one then; the next comment opens it again.
