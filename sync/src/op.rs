use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::id::{FileHash, Id, ProjectId, UserId};
use crate::segment::{Segment, SegmentKey};
use crate::term::Term;
use crate::timestamp::Timestamp;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Op {
    pub id: Id,
    pub project: ProjectId,
    pub author: UserId,
    pub at: Timestamp,
    pub kind: OpKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOp {
    pub id: Id,
    pub edited_at: Timestamp,
    pub kind: OpKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OpAnswer {
    Accepted { seq: u64 },
    Refused { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOp {
    pub seq: u64,
    pub op: Op,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OpKind {
    SegmentSaved {
        segment: Segment,
        #[serde(default)]
        bulk: bool,
    },
    FileAdded {
        path: String,
        original: FileHash,
        settings: FileSettings,
    },
    FileReplaced {
        path: String,
        original: FileHash,
        settings: FileSettings,
        segments: Vec<Segment>,
        whole_units: Vec<String>,
    },
    FileSettingsSet {
        path: String,
        settings: FileSettings,
    },
    FileDeleted {
        path: String,
    },
    TermSaved {
        id: Id,
        term: Term,
    },
    TermDeleted {
        id: Id,
    },
    CommentAdded {
        segment: SegmentKey,
        text: String,
        mentions: Vec<UserId>,
    },
    CommentDeleted {
        comment: Id,
    },
    ThreadResolved {
        segment: SegmentKey,
    },
    ThreadReopened {
        segment: SegmentKey,
    },
    ProjectSettingSet {
        name: String,
        value: Value,
    },
    IgnoredWordAdded {
        word: String,
    },
    IgnoredWordRemoved {
        word: String,
    },
    RuleTurnedOff {
        rule: String,
    },
    RuleTurnedOn {
        rule: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSettings {
    pub filter: String,
    pub columns: Option<Value>,
    pub structure: Option<Value>,
}

#[must_use]
pub fn is_consistent(op: &Op) -> bool {
    match &op.kind {
        OpKind::FileReplaced { path, segments, .. } => {
            segments.iter().all(|segment| segment.key.path == *path)
        }
        _ => true,
    }
}
