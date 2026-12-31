use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

use crate::record::Entry;
use crate::translation::Status;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Display, EnumString,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Role {
    Translator,
    Editor,
    Lead,
    Admin,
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
pub fn needed(new: &Entry, stored: Option<&Entry>) -> Vec<Action> {
    match new {
        Entry::File { .. } => vec![Action::ManageDocuments],
        Entry::Text { .. } | Entry::Place { .. } => translation_needed(new, stored),
        Entry::Term { value: Some(_), .. }
            if !matches!(stored, Some(Entry::Term { value: Some(_), .. })) =>
        {
            vec![Action::AddTerms]
        }
        Entry::Term { .. } => vec![Action::EditTerms],
        Entry::Comment { .. } | Entry::Thread { .. } => vec![Action::Comment],
        Entry::Setting { .. } | Entry::Word { .. } | Entry::Rule { .. } => {
            vec![Action::ManageSettings]
        }
    }
}

#[must_use]
pub fn may_apply(role: Role, new: &Entry, stored: Option<&Entry>) -> bool {
    needed(new, stored)
        .into_iter()
        .all(|action| allowed(role, action))
}

fn translation_needed(new: &Entry, stored: Option<&Entry>) -> Vec<Action> {
    let mut actions = vec![Action::EditSegments];
    let target = |entry: &Entry| entry.translation().and_then(|text| text.target.clone());
    let is_approved = |entry: &Entry| {
        entry
            .translation()
            .is_some_and(|text| text.status == Status::Approved)
    };
    let approved_text_kept =
        stored.is_some_and(|stored| is_approved(stored) && target(stored) == target(new));
    if is_approved(new) != approved_text_kept {
        actions.push(Action::Approve);
    }
    if is_hidden(new) || stored.is_some_and(is_hidden) {
        actions.push(Action::HideSegments);
    }
    actions
}

fn is_hidden(entry: &Entry) -> bool {
    matches!(entry, Entry::Place { value: Some(value), .. } if value.hidden)
}
