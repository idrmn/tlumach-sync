use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::op::OpKind;
use crate::parse_error::ParseError;
use crate::segment::{SegmentRecord, Status};

/// Bottom up: the derived order makes a higher role compare greater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Translator,
    Editor,
    Lead,
    Admin,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Translator => "translator",
            Self::Editor => "editor",
            Self::Lead => "lead",
            Self::Admin => "admin",
        })
    }
}

impl FromStr for Role {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        match text {
            "translator" => Ok(Self::Translator),
            "editor" => Ok(Self::Editor),
            "lead" => Ok(Self::Lead),
            "admin" => Ok(Self::Admin),
            _ => Err(ParseError::new("role")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CreateProjects,
    ManageDocuments,
    ManageSettings,
    UploadTranslations,
    HideSegments,
    Pretranslate,
    ManagePeople,
    DeleteOthers,
    Approve,
    ReplaceAll,
    EditTerms,
    AddTerms,
    EditSegments,
    Comment,
}

const fn least(action: Action) -> Role {
    match action {
        Action::CreateProjects
        | Action::ManageDocuments
        | Action::ManageSettings
        | Action::UploadTranslations
        | Action::HideSegments
        | Action::Pretranslate
        | Action::ManagePeople
        | Action::DeleteOthers => Role::Lead,
        Action::Approve | Action::ReplaceAll | Action::EditTerms => Role::Editor,
        Action::AddTerms | Action::EditSegments | Action::Comment => Role::Translator,
    }
}

#[must_use]
pub fn allowed(role: Role, action: Action) -> bool {
    role >= least(action)
}

#[must_use]
pub fn is_project_role(role: Role) -> bool {
    role <= Role::Editor
}

#[must_use]
pub fn manages(me: Role, their: Option<Role>) -> bool {
    allowed(me, Action::ManagePeople) && their < Some(me)
}

#[must_use]
pub fn may_give(me: Role, their: Option<Role>, role: Option<Role>) -> bool {
    manages(me, their) && role < Some(me)
}

#[must_use]
pub fn needed(kind: &OpKind, stored: Option<&SegmentRecord>, term_known: bool) -> Vec<Action> {
    match kind {
        OpKind::SegmentSaved { segment, .. } => segment_needed(&segment.record, stored),
        OpKind::FileAdded { .. }
        | OpKind::FileReplaced { .. }
        | OpKind::FileSettingsSet { .. }
        | OpKind::FileDeleted { .. } => vec![Action::ManageDocuments],
        OpKind::TermSaved { .. } if !term_known => vec![Action::AddTerms],
        OpKind::TermSaved { .. } | OpKind::TermDeleted { .. } => vec![Action::EditTerms],
        OpKind::CommentAdded { .. }
        | OpKind::CommentDeleted { .. }
        | OpKind::ThreadResolved { .. }
        | OpKind::ThreadReopened { .. } => vec![Action::Comment],
        OpKind::ProjectSettingSet { .. }
        | OpKind::IgnoredWordAdded { .. }
        | OpKind::IgnoredWordRemoved { .. }
        | OpKind::RuleTurnedOff { .. }
        | OpKind::RuleTurnedOn { .. } => vec![Action::ManageSettings],
    }
}

#[must_use]
pub fn may_apply(
    role: Role,
    kind: &OpKind,
    stored: Option<&SegmentRecord>,
    term_known: bool,
) -> bool {
    needed(kind, stored, term_known)
        .into_iter()
        .all(|action| allowed(role, action))
}

fn segment_needed(new: &SegmentRecord, stored: Option<&SegmentRecord>) -> Vec<Action> {
    let mut actions = vec![Action::EditSegments];
    // Saving an approved text unchanged needs no Approve; dropping that approval does.
    let approved_text_kept = stored
        .is_some_and(|stored| stored.status == Status::Approved && stored.target == new.target);
    if (new.status == Status::Approved) != approved_text_kept {
        actions.push(Action::Approve);
    }
    if new.hidden || stored.is_some_and(|stored| stored.hidden) {
        actions.push(Action::HideSegments);
    }
    actions
}
