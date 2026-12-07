use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use rusqlite::{OptionalExtension as _, Transaction, TransactionBehavior};
use serde::Deserialize;
use tlumach_sync::op;
use tlumach_sync::role;
use tlumach_sync::{LoggedOp, NewOp, Op, OpAnswer, OpKind, ProjectId, Role, Timestamp, UserId};

use crate::api::app::{self, App};
use crate::api::refusal::Refusal;
use crate::api::rowid::Rowid;
use crate::api::signed::Signed;
use crate::api::state;
use crate::column;

const PAGE: u32 = 1000;

#[derive(Deserialize)]
pub struct Since {
    #[serde(default)]
    since: Rowid,
    limit: Option<u32>,
}

struct Author {
    project: ProjectId,
    user: UserId,
    role: Role,
    now: Timestamp,
}

pub async fn post(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<Json<Vec<OpAnswer>>, Refusal> {
    let project = path?.0.project();
    let batch: Vec<NewOp> = signed.json()?;
    let mut connection = app.database()?;
    let author = Author {
        project,
        user: signed.user,
        role: app::role(&connection, project, signed.user)?,
        now: app::now(),
    };
    // A deferred transaction fails at once on upgrade to a write, ignoring `busy_timeout`.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut answers = Vec::with_capacity(batch.len());
    for new in batch {
        answers.push(take(&transaction, &author, new)?);
    }
    transaction.commit()?;
    Ok(Json(answers))
}

pub async fn list(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    query: Result<Query<Since>, QueryRejection>,
    signed: Signed,
) -> Result<Json<Vec<LoggedOp>>, Refusal> {
    let project = path?.0.project();
    let Query(since) = query?;
    let connection = app.database()?;
    app::role(&connection, project, signed.user)?;
    let mut statement = connection.prepare(
        "SELECT seq, id, author, at, kind FROM ops
         WHERE project_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
    )?;
    let limit = since.limit.unwrap_or(PAGE).min(PAGE);
    let ops = statement
        .query_map((project.0, since.since.0, limit), |row| {
            Ok(LoggedOp {
                seq: row.get(0)?,
                op: Op {
                    id: column::parsed(row, 1)?,
                    project,
                    author: UserId(row.get(2)?),
                    at: Timestamp(row.get(3)?),
                    kind: column::json(row, 4)?,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<LoggedOp>>>()?;
    Ok(Json(ops))
}

fn take(transaction: &Transaction<'_>, author: &Author, new: NewOp) -> rusqlite::Result<OpAnswer> {
    let earlier: Option<(u64, u64)> = transaction
        .query_row(
            "SELECT seq, project_id FROM ops WHERE id = ?1",
            [new.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((seq, project)) = earlier {
        return Ok(if project == author.project.0 {
            OpAnswer::Accepted { seq }
        } else {
            refused("another project's op has this id")
        });
    }
    let op = Op {
        id: new.id,
        project: author.project,
        author: author.user,
        at: new.edited_at.min(author.now),
        kind: new.kind,
    };
    if let Some(reason) = refusal(transaction, author.role, &op)? {
        return Ok(refused(reason));
    }
    let seq = append(transaction, &op)?;
    Ok(OpAnswer::Accepted { seq })
}

pub fn append(transaction: &Transaction<'_>, op: &Op) -> rusqlite::Result<u64> {
    transaction
        .prepare_cached(
            "INSERT INTO ops (id, project_id, author, at, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute((
            op.id.to_string(),
            op.project.0,
            op.author.0,
            op.at.0,
            column::to_json(&op.kind)?,
        ))?;
    let seq = transaction.last_insert_rowid().cast_unsigned();
    state::apply(transaction, op, seq)?;
    Ok(seq)
}

pub fn refusal(
    transaction: &Transaction<'_>,
    role: Role,
    op: &Op,
) -> rusqlite::Result<Option<&'static str>> {
    if !op::is_consistent(op) {
        return Ok(Some("the op holds rows of another file"));
    }
    let stored = match &op.kind {
        OpKind::SegmentSaved { segment, .. } => {
            state::record(transaction, op.project, &segment.key)?
        }
        _ => None,
    };
    let term_known = match &op.kind {
        OpKind::TermSaved { id, .. } => state::term_known(transaction, op.project, *id)?,
        _ => false,
    };
    if !role::may_apply(role, &op.kind, stored.as_ref(), term_known) {
        return Ok(Some("your role does not allow this"));
    }
    Ok(match &op.kind {
        OpKind::CommentDeleted { comment } => {
            (!state::may_delete_comment(transaction, op.project, op.author, role, *comment)?)
                .then_some("only your own last comment of an open thread can be deleted")
        }
        _ => None,
    })
}

fn refused(reason: &str) -> OpAnswer {
    OpAnswer::Refused {
        reason: reason.to_owned(),
    }
}
