use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, Transaction};
use tlumach_sync::record::PAGE;
use tlumach_sync::role;
use tlumach_sync::thread;
use tlumach_sync::{
    Action, Answer, Columns, Comment, Entry, Id, Kind, Place, ProjectId, Record, Role, Timestamp,
    UserId,
};

use crate::column;
use crate::data;

pub struct Sender<'a> {
    pub project: ProjectId,
    pub user: UserId,
    pub role: Role,
    pub now: Timestamp,
    pub blobs: &'a Path,
}

pub fn since(
    connection: &Connection,
    project: ProjectId,
    after: u64,
) -> rusqlite::Result<Vec<Record>> {
    connection
        .prepare_cached(
            "SELECT kind, key, value, author, at, rev FROM records
             WHERE project_id = ?1 AND rev > ?2 ORDER BY rev LIMIT ?3",
        )?
        .query_map((project.0, after, PAGE), column::record)?
        .collect()
}

pub fn take(
    transaction: &Transaction<'_>,
    sender: &Sender<'_>,
    mut new: Record,
) -> rusqlite::Result<Answer> {
    new.at = new.at.min(sender.now);
    if !role::allowed(sender.role, Action::ManageDocuments) {
        new.author = sender.user;
    }
    let columns = column::columns(&new.entry)?;
    let stored = stored(transaction, sender.project, columns.kind, &columns.key)?;
    if let Some(stored) = &stored
        && stored.entry == new.entry
    {
        return Ok(Answer::Taken {
            rev: stored.rev,
            author: stored.author,
            at: stored.at,
        });
    }
    if let Some(reason) = refusal(transaction, sender, &new, stored.as_ref())? {
        return Ok(Answer::Refused {
            reason: reason.to_owned(),
        });
    }
    if stored.is_some_and(|stored| stored.rev != new.rev && !new.goes_over(&stored)) {
        return Ok(Answer::PullFirst);
    }
    let rev = put(transaction, sender.project, &columns, &new)?;
    Ok(Answer::Taken {
        rev,
        author: new.author,
        at: new.at,
    })
}

fn put(
    transaction: &Transaction<'_>,
    project: ProjectId,
    columns: &Columns,
    new: &Record,
) -> rusqlite::Result<u64> {
    transaction
        .prepare_cached(
            "INSERT OR REPLACE INTO records (project_id, kind, key, value, author, at, rev)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, coalesce(max(rev), 0) + 1
             FROM records WHERE project_id = ?1
             RETURNING rev",
        )?
        .query_row(
            (
                project.0,
                columns.kind.to_string(),
                &columns.key,
                &columns.value,
                new.author.0,
                new.at.0,
            ),
            |row| row.get(0),
        )
}

fn stored(
    transaction: &Transaction<'_>,
    project: ProjectId,
    kind: Kind,
    key: &str,
) -> rusqlite::Result<Option<Record>> {
    transaction
        .prepare_cached(
            "SELECT kind, key, value, author, at, rev FROM records
             WHERE project_id = ?1 AND kind = ?2 AND key = ?3",
        )?
        .query_row((project.0, kind.to_string(), key), column::record)
        .optional()
}

fn refusal(
    transaction: &Transaction<'_>,
    sender: &Sender<'_>,
    new: &Record,
    stored: Option<&Record>,
) -> rusqlite::Result<Option<&'static str>> {
    let common = common_text(transaction, sender.project, new, stored)?;
    let now = common.as_ref().or(stored).map(|record| &record.entry);
    if !role::may_apply(sender.role, &new.entry, now) {
        return Ok(Some("your role does not allow this"));
    }
    let stored_comment = stored.and_then(|stored| match &stored.entry {
        Entry::Comment { value, .. } => Some((stored.author, value.as_ref()?)),
        _ => None,
    });
    Ok(match (&new.entry, stored_comment) {
        (
            Entry::File {
                key,
                value: Some(_),
            },
            _,
        ) if has_other_case(transaction, sender.project, key)? => {
            Some("a file whose name differs only in letter case is there already")
        }
        (
            Entry::File {
                value: Some(file), ..
            },
            _,
        ) => {
            let original = data::original(sender.blobs, sender.project, file.original);
            (!original.is_file()).then_some("the original of this file is not on the server")
        }
        (
            Entry::Comment {
                value: Some(value), ..
            },
            Some((author, comment)),
        ) => (!thread::may_change(
            sender.user,
            sender.role,
            (author, comment),
            (new.author, value),
        ))
        .then_some("only its author changes a comment"),
        (Entry::Comment { key, value: None }, Some((_, comment))) => {
            (!may_delete(transaction, sender, &comment.place, *key)?)
                .then_some("only your own last comment of a thread can be deleted")
        }
        _ => None,
    })
}

fn has_other_case(
    transaction: &Transaction<'_>,
    project: ProjectId,
    path: &str,
) -> rusqlite::Result<bool> {
    transaction
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM records WHERE project_id = ?1 AND kind = 'file'
                 AND key <> ?2 AND key = ?2 COLLATE NOCASE AND value IS NOT NULL)",
        )?
        .query_row((project.0, path), |row| row.get(0))
}

fn may_delete(
    transaction: &Transaction<'_>,
    sender: &Sender<'_>,
    place: &Place,
    comment: Id,
) -> rusqlite::Result<bool> {
    let comments = transaction
        .prepare_cached(
            "SELECT key, author, at, value ->> '$.mentions' FROM records
             WHERE project_id = ?1 AND kind = 'comment' AND value ->> '$.place' = ?2
             ORDER BY at, key",
        )?
        .query_map((sender.project.0, place.to_string()), |row| {
            Ok(Comment {
                id: column::parsed(row, 0)?,
                author: UserId(row.get(1)?),
                at: Timestamp(row.get(2)?),
                mentions: column::json(row, 3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<Comment>>>()?;
    Ok(thread::may_delete(
        sender.user,
        sender.role,
        &comments,
        comment,
    ))
}

fn common_text(
    transaction: &Transaction<'_>,
    project: ProjectId,
    new: &Record,
    stored_place: Option<&Record>,
) -> rusqlite::Result<Option<Record>> {
    match &new.entry {
        Entry::Place { key, .. }
            if stored_place.is_none_or(|place| place.entry.translation().is_none()) =>
        {
            stored(transaction, project, Kind::Text, &key.text.0)
        }
        _ => Ok(None),
    }
}
