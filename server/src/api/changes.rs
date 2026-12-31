use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use rusqlite::TransactionBehavior;
use serde::Deserialize;
use tlumach_sync::{Answer, Record};

use crate::api::app::{self, App};
use crate::api::refusal::Refusal;
use crate::api::rowid::{IdPath, Rowid};
use crate::api::signed::Signed;
use crate::changes::{self, Sender};

#[derive(Deserialize)]
pub struct After {
    after: Rowid,
}

pub async fn list(
    State(app): State<Arc<App>>,
    path: IdPath,
    query: Result<Query<After>, QueryRejection>,
    signed: Signed,
) -> Result<Json<Vec<Record>>, Refusal> {
    let project = path?.0.project();
    let Query(After { after }) = query?;
    let connection = app.database()?;
    app::role(&connection, project, signed.user)?;
    Ok(Json(changes::since(&connection, project, after.0)?))
}

pub async fn post(
    State(app): State<Arc<App>>,
    path: IdPath,
    signed: Signed,
) -> Result<Json<Vec<Answer>>, Refusal> {
    let project = path?.0.project();
    let batch: Vec<Record> = signed.json()?;
    let mut connection = app.database()?;
    let sender = Sender {
        project,
        user: signed.user,
        role: app::role(&connection, project, signed.user)?,
        now: app::now(),
        blobs: app.blobs(),
    };
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let answers = batch
        .into_iter()
        .map(|new| changes::take(&transaction, &sender, new))
        .collect::<rusqlite::Result<Vec<Answer>>>()?;
    transaction.commit()?;
    Ok(Json(answers))
}
