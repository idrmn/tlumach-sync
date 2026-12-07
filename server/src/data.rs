use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, OpenFlags};
use tlumach_sync::{HMAC_BYTES, ServerSecret};

const DATABASE: &str = "tlumach.db";
const SECRET: &str = "server.secret";
const BLOBS: &str = "blobs";

const SCHEMA_VERSION: u32 = 2;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
CREATE TABLE server (public_host TEXT NOT NULL);
-- AUTOINCREMENT never reuses the id of a removed user, whose old keys derive from it.
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK (role IN ('admin', 'lead', 'member')),
    key_version INTEGER NOT NULL
);
CREATE TABLE projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    source_language TEXT NOT NULL,
    target_language TEXT NOT NULL
);
CREATE TABLE members (
    project_id INTEGER NOT NULL REFERENCES projects (id),
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('editor', 'translator')),
    PRIMARY KEY (project_id, user_id)
);
-- Who works in which project, with what role: the Admin and Leads in every one, others as members.
CREATE VIEW access AS
SELECT projects.id AS project_id, users.id AS user_id,
       iif(users.role = 'member', members.role, users.role) AS role
FROM projects CROSS JOIN users
LEFT JOIN members ON members.project_id = projects.id AND members.user_id = users.id
WHERE users.role <> 'member' OR members.role IS NOT NULL;
CREATE TABLE ops (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    project_id INTEGER NOT NULL REFERENCES projects (id),
    author INTEGER NOT NULL,
    at INTEGER NOT NULL,
    kind TEXT NOT NULL
);
CREATE INDEX ops_by_project ON ops (project_id, seq);
CREATE TABLE segments (
    project_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    unit_id TEXT NOT NULL,
    mid TEXT NOT NULL,
    record TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (project_id, path, unit_id, mid)
) WITHOUT ROWID;
-- When each file was last replaced: a row's op made before that loses to the file's own reading.
CREATE TABLE files (
    project_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    replaced_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, path)
) WITHOUT ROWID;
CREATE TABLE terms (
    project_id INTEGER NOT NULL,
    id TEXT NOT NULL,
    PRIMARY KEY (project_id, id)
) WITHOUT ROWID;
CREATE TABLE threads (
    project_id INTEGER NOT NULL,
    path TEXT NOT NULL,
    unit_id TEXT NOT NULL,
    mid TEXT NOT NULL,
    resolved INTEGER NOT NULL,
    PRIMARY KEY (project_id, path, unit_id, mid)
) WITHOUT ROWID;
CREATE TABLE comments (
    project_id INTEGER NOT NULL,
    id TEXT NOT NULL,
    path TEXT NOT NULL,
    unit_id TEXT NOT NULL,
    mid TEXT NOT NULL,
    author INTEGER NOT NULL,
    mentions TEXT NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (project_id, id)
) WITHOUT ROWID;
";

pub fn create(dir: &Path, public_host: &str) -> Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| format!("cannot create {}", dir.display()))?;
    // DirBuilder sets the mode only on a folder it creates.
    fs::set_permissions(dir, Permissions::from_mode(0o700))
        .with_context(|| format!("cannot make {} private", dir.display()))?;
    let database = dir.join(DATABASE);
    if database.exists() {
        bail!("{} already exists", database.display());
    }
    let mut secret = [0; HMAC_BYTES];
    getrandom::fill(&mut secret).context("no random numbers from the system")?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join(SECRET))
        .and_then(|mut file| file.write_all(&secret))
        .context("cannot write the server secret")?;
    fill(&Connection::open(&database)?, public_host)?;
    Ok(())
}

pub fn open(dir: &Path) -> Result<(Connection, ServerSecret)> {
    let database = dir.join(DATABASE);
    let connection = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .with_context(|| format!("cannot open {}: run init first", database.display()))?;
    let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != SCHEMA_VERSION {
        bail!(
            "{} has schema version {version}; this server reads version {SCHEMA_VERSION} only",
            database.display()
        );
    }
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    let mut secret = [0; HMAC_BYTES];
    File::open(dir.join(SECRET))
        .and_then(|mut file| file.read_exact(&mut secret))
        .context("cannot read the server secret")?;
    Ok((connection, ServerSecret(secret)))
}

pub fn blobs(dir: &Path) -> PathBuf {
    dir.join(BLOBS)
}

#[cfg(test)]
pub fn in_memory(public_host: &str) -> Connection {
    let connection = Connection::open_in_memory().expect("SQLite opens a database in memory");
    fill(&connection, public_host).expect("the schema is valid SQL");
    connection
}

fn fill(connection: &Connection, public_host: &str) -> rusqlite::Result<()> {
    connection.execute_batch(SCHEMA)?;
    connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    connection.execute(
        "INSERT INTO server (public_host) VALUES (?1)",
        [public_host],
    )?;
    Ok(())
}
