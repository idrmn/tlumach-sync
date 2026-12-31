use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::id::UserId;
use crate::timestamp::Timestamp;

pub const PRESENCE_TTL: Duration = Duration::from_mins(3);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceRequest {
    pub path: Option<String>,
    pub row: Option<PresenceRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PresenceRow {
    pub unit_id: String,
    pub mid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub user: UserId,
    pub path: String,
    pub row: Option<PresenceRow>,
    pub until: Timestamp,
}
