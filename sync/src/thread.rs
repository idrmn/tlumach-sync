use std::collections::BTreeSet;
use std::iter;

use crate::comment::CommentValue;
use crate::id::{Id, UserId};
use crate::role::{self, Action, Role};
use crate::timestamp::Timestamp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: Id,
    pub author: UserId,
    pub at: Timestamp,
    pub mentions: Vec<UserId>,
}

#[must_use]
pub fn is_resolved(resolved: Option<Id>, comments: &[Comment]) -> bool {
    resolved.is_some() && comments.last().map(|last| last.id) == resolved
}

#[must_use]
pub fn should_answer(comments: &[Comment]) -> BTreeSet<UserId> {
    let Some(last) = comments.last() else {
        return BTreeSet::new();
    };
    let mut people: BTreeSet<UserId> = if last.mentions.is_empty() {
        comments
            .iter()
            .flat_map(|comment| iter::once(comment.author).chain(comment.mentions.iter().copied()))
            .collect()
    } else {
        last.mentions.iter().copied().collect()
    };
    people.remove(&last.author);
    people
}

#[must_use]
pub fn may_delete(user: UserId, role: Role, comments: &[Comment], comment: Id) -> bool {
    comments.last().is_some_and(|last| {
        last.id == comment && (last.author == user || role::allowed(role, Action::DeleteOthers))
    })
}

#[must_use]
pub fn may_change(
    user: UserId,
    role: Role,
    (author, stored): (UserId, &CommentValue),
    (new_author, new): (UserId, &CommentValue),
) -> bool {
    let is_only_moved = new.text == stored.text && new.mentions == stored.mentions;
    new_author == author
        && (user == author || (is_only_moved && role::allowed(role, Action::ManageDocuments)))
}
