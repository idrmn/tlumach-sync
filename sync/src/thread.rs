use std::collections::BTreeSet;
use std::iter;

use crate::id::{Id, UserId};
use crate::op::OpKind;
use crate::role::{self, Action, Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    Open,
    Resolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: Id,
    pub author: UserId,
    pub mentions: Vec<UserId>,
}

#[must_use]
pub fn state_after(state: ThreadState, kind: &OpKind) -> ThreadState {
    match kind {
        OpKind::CommentAdded { .. } | OpKind::ThreadReopened { .. } => ThreadState::Open,
        OpKind::ThreadResolved { .. } => ThreadState::Resolved,
        _ => state,
    }
}

#[must_use]
pub fn should_answer(state: ThreadState, comments: &[Comment]) -> BTreeSet<UserId> {
    let (ThreadState::Open, Some(last)) = (state, comments.last()) else {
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
pub fn may_delete(
    user: UserId,
    role: Role,
    state: ThreadState,
    comments: &[Comment],
    comment: Id,
) -> bool {
    state == ThreadState::Open
        && comments.last().is_some_and(|last| {
            last.id == comment && (last.author == user || role::allowed(role, Action::DeleteOthers))
        })
}
