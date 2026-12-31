use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use axum::http::StatusCode;
use tlumach_sync::presence::PRESENCE_TTL;
use tlumach_sync::{Presence, PresenceRequest, PresenceRow, ProjectId, Timestamp, UserId};

use crate::api::refusal::Refusal;

const PATH_LIMIT: usize = 4096;

#[derive(Default)]
pub struct PresenceTable(Mutex<Entries>);

type Entries = HashMap<(ProjectId, UserId), Present>;

struct Present {
    path: String,
    row: Option<PresenceRow>,
    until: Timestamp,
}

impl PresenceTable {
    pub fn set(
        &self,
        project: ProjectId,
        user: UserId,
        request: PresenceRequest,
        now: Timestamp,
    ) -> Result<(), Refusal> {
        check_lengths(&request)?;
        let mut table = self.live(now)?;
        match request.path {
            Some(path) => {
                let ttl = i64::try_from(PRESENCE_TTL.as_millis()).unwrap_or(i64::MAX);
                let until = Timestamp(now.0.saturating_add(ttl));
                let row = request.row;
                table.insert((project, user), Present { path, row, until });
            }
            None => {
                table.remove(&(project, user));
            }
        }
        Ok(())
    }

    pub fn list(&self, project: ProjectId, now: Timestamp) -> Result<Vec<Presence>, Refusal> {
        let table = self.live(now)?;
        let mut entries: Vec<Presence> = table
            .iter()
            .filter(|((of, _), _)| *of == project)
            .map(|((_, user), present)| Presence {
                user: *user,
                path: present.path.clone(),
                row: present.row.clone(),
                until: present.until,
            })
            .collect();
        entries.sort_by_key(|entry| entry.user);
        Ok(entries)
    }

    fn live(&self, now: Timestamp) -> Result<MutexGuard<'_, Entries>, Refusal> {
        let mut table = self
            .0
            .lock()
            .map_err(|_| Refusal::internal(&"a request panicked while it held presence"))?;
        table.retain(|_, present| present.until > now);
        Ok(table)
    }
}

fn check_lengths(request: &PresenceRequest) -> Result<(), Refusal> {
    let too_long = |text: &str| text.len() > PATH_LIMIT;
    if request.path.as_deref().is_some_and(too_long) {
        return Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "the file path is too long",
        ));
    }
    if let Some(row) = &request.row
        && (too_long(&row.unit_id) || too_long(&row.mid))
    {
        return Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "the row's id is too long",
        ));
    }
    Ok(())
}
