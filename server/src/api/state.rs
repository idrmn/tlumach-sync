use rusqlite::{OptionalExtension as _, Transaction};
use tlumach_sync::thread;
use tlumach_sync::{
    Comment, Id, Op, OpKind, ProjectId, Role, Segment, SegmentKey, SegmentRecord, ThreadState,
    UserId,
};

use crate::column;

const ROW: &str = "project_id = ?1 AND path = ?2 AND unit_id = ?3 AND mid = ?4";

pub fn record(
    transaction: &Transaction<'_>,
    project: ProjectId,
    key: &SegmentKey,
) -> rusqlite::Result<Option<SegmentRecord>> {
    transaction
        .query_row(
            &format!("SELECT record FROM segments WHERE {ROW}"),
            (project.0, &key.path, &key.unit_id, &key.mid),
            |row| column::json(row, 0),
        )
        .optional()
}

pub fn term_known(
    transaction: &Transaction<'_>,
    project: ProjectId,
    term: Id,
) -> rusqlite::Result<bool> {
    transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM terms WHERE project_id = ?1 AND id = ?2)",
        (project.0, term.to_string()),
        |row| row.get(0),
    )
}

pub fn may_delete_comment(
    transaction: &Transaction<'_>,
    project: ProjectId,
    user: UserId,
    role: Role,
    comment: Id,
) -> rusqlite::Result<bool> {
    let key = transaction
        .query_row(
            "SELECT path, unit_id, mid FROM comments WHERE project_id = ?1 AND id = ?2",
            (project.0, comment.to_string()),
            |row| {
                Ok(SegmentKey {
                    path: row.get(0)?,
                    unit_id: row.get(1)?,
                    mid: row.get(2)?,
                })
            },
        )
        .optional()?;
    let Some(key) = key else {
        return Ok(false);
    };
    let mut statement = transaction.prepare(&format!(
        "SELECT id, author, mentions FROM comments WHERE {ROW} ORDER BY seq"
    ))?;
    let comments = statement
        .query_map((project.0, &key.path, &key.unit_id, &key.mid), |row| {
            Ok(Comment {
                id: column::parsed(row, 0)?,
                author: UserId(row.get(1)?),
                mentions: column::json(row, 2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<Comment>>>()?;
    let state = thread_state(transaction, project, &key)?;
    Ok(thread::may_delete(user, role, state, &comments, comment))
}

pub fn apply(transaction: &Transaction<'_>, op: &Op, seq: u64) -> rusqlite::Result<()> {
    let project = op.project.0;
    match &op.kind {
        OpKind::SegmentSaved { segment, .. } => save(transaction, op, segment),
        OpKind::FileAdded { path, .. } => transaction
            .execute(
                "DELETE FROM files WHERE project_id = ?1 AND path = ?2",
                (project, path),
            )
            .map(drop),
        OpKind::FileReplaced { path, segments, .. } => {
            transaction.execute(
                "DELETE FROM segments WHERE project_id = ?1 AND path = ?2 AND at <= ?3",
                (project, path, op.at.0),
            )?;
            transaction.execute(
                "INSERT INTO files (project_id, path, replaced_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET replaced_at = max(replaced_at, excluded.replaced_at)",
                (project, path, op.at.0),
            )?;
            for segment in segments {
                save(transaction, op, segment)?;
            }
            Ok(())
        }
        OpKind::FileDeleted { path } => {
            for table in ["segments", "files"] {
                transaction.execute(
                    &format!("DELETE FROM {table} WHERE project_id = ?1 AND path = ?2"),
                    (project, path),
                )?;
            }
            Ok(())
        }
        OpKind::CommentAdded {
            segment, mentions, ..
        } => {
            transaction.execute(
                "INSERT INTO comments (project_id, id, path, unit_id, mid, author, mentions, seq)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                (
                    project,
                    op.id.to_string(),
                    &segment.path,
                    &segment.unit_id,
                    &segment.mid,
                    op.author.0,
                    column::to_json(mentions)?,
                    seq,
                ),
            )?;
            set_thread_state(transaction, op, segment)
        }
        OpKind::CommentDeleted { comment } => transaction
            .execute(
                "DELETE FROM comments WHERE project_id = ?1 AND id = ?2",
                (project, comment.to_string()),
            )
            .map(drop),
        OpKind::ThreadResolved { segment } | OpKind::ThreadReopened { segment } => {
            set_thread_state(transaction, op, segment)
        }
        OpKind::TermSaved { id, .. } => transaction
            .execute(
                "INSERT OR IGNORE INTO terms (project_id, id) VALUES (?1, ?2)",
                (project, id.to_string()),
            )
            .map(drop),
        OpKind::TermDeleted { id } => transaction
            .execute(
                "DELETE FROM terms WHERE project_id = ?1 AND id = ?2",
                (project, id.to_string()),
            )
            .map(drop),
        _ => Ok(()),
    }
}

/// A tie in `at` goes to this op, the later one the server received.
fn save(transaction: &Transaction<'_>, op: &Op, segment: &Segment) -> rusqlite::Result<()> {
    let key = &segment.key;
    transaction.execute(
        "INSERT INTO segments (project_id, path, unit_id, mid, record, at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE NOT EXISTS (SELECT 1 FROM files
                           WHERE project_id = ?1 AND path = ?2 AND replaced_at > ?6)
         ON CONFLICT DO UPDATE SET record = excluded.record, at = excluded.at
         WHERE excluded.at >= segments.at",
        (
            op.project.0,
            &key.path,
            &key.unit_id,
            &key.mid,
            column::to_json(&segment.record)?,
            op.at.0,
        ),
    )?;
    Ok(())
}

fn thread_state(
    transaction: &Transaction<'_>,
    project: ProjectId,
    key: &SegmentKey,
) -> rusqlite::Result<ThreadState> {
    let resolved: Option<bool> = transaction
        .query_row(
            &format!("SELECT resolved FROM threads WHERE {ROW}"),
            (project.0, &key.path, &key.unit_id, &key.mid),
            |row| row.get(0),
        )
        .optional()?;
    Ok(if resolved == Some(true) {
        ThreadState::Resolved
    } else {
        ThreadState::Open
    })
}

fn set_thread_state(
    transaction: &Transaction<'_>,
    op: &Op,
    key: &SegmentKey,
) -> rusqlite::Result<()> {
    let state = thread::state_after(thread_state(transaction, op.project, key)?, &op.kind);
    transaction.execute(
        "INSERT INTO threads (project_id, path, unit_id, mid, resolved)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT DO UPDATE SET resolved = excluded.resolved",
        (
            op.project.0,
            &key.path,
            &key.unit_id,
            &key.mid,
            state == ThreadState::Resolved,
        ),
    )?;
    Ok(())
}
