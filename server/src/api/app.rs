use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use rusqlite::Connection;
use tlumach_sync::role;
use tlumach_sync::signing;
use tlumach_sync::{
    Action, ProjectId, RefusalKind, Role, ServerSecret, Timestamp, UserId, UserKey,
};

use crate::api::presence_table::PresenceTable;
use crate::api::refusal::Refusal;
use crate::people;

pub struct App {
    database: Mutex<Connection>,
    secret: ServerSecret,
    presence: PresenceTable,
    blobs: PathBuf,
}

impl App {
    pub fn new(connection: Connection, secret: ServerSecret, blobs: PathBuf) -> Self {
        Self {
            database: Mutex::new(connection),
            secret,
            presence: PresenceTable::default(),
            blobs,
        }
    }

    pub fn database(&self) -> Result<MutexGuard<'_, Connection>, Refusal> {
        self.database
            .lock()
            .map_err(|_| Refusal::internal(&"a request panicked while it held the database"))
    }

    pub fn lead_database(
        &self,
        user: UserId,
        action: Action,
    ) -> Result<(MutexGuard<'_, Connection>, Role), Refusal> {
        let connection = self.database()?;
        let role = people::server_role(&connection, user)?
            .filter(|role| role::allowed(*role, action))
            .ok_or(Refusal::new(
                StatusCode::FORBIDDEN,
                "only the Admin and Leads do this",
            ))?;
        Ok((connection, role))
    }

    pub fn user_key(&self, user: UserId, key_version: u32) -> UserKey {
        signing::user_key(&self.secret, user, key_version)
    }

    pub fn secret(&self) -> &ServerSecret {
        &self.secret
    }

    pub fn presence(&self) -> &PresenceTable {
        &self.presence
    }

    pub fn blobs(&self) -> &Path {
        &self.blobs
    }
}

pub fn role(connection: &Connection, project: ProjectId, user: UserId) -> Result<Role, Refusal> {
    people::role_in(connection, project, user)?.ok_or(Refusal::of(
        StatusCode::FORBIDDEN,
        RefusalKind::NotMember,
        "you are not a member of this project",
    ))
}

pub fn now() -> Timestamp {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is past 1970");
    Timestamp(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
}
