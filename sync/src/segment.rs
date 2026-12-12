use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub key: SegmentKey,
    pub record: SegmentRecord,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SegmentKey {
    pub path: String,
    pub unit_id: String,
    pub mid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentRecord {
    pub target: Option<String>,
    pub status: Status,
    pub alternative: bool,
    pub hidden: bool,
    pub ignored_issues: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Display, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Status {
    New,
    Translated,
    Fuzzy,
    Approved,
}

impl Status {
    #[must_use]
    pub fn is_done(self) -> bool {
        matches!(self, Self::Translated | Self::Approved)
    }
}
