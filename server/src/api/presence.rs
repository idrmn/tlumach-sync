use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use tlumach_sync::{Presence, PresenceRequest};

use crate::api::app::{self, App};
use crate::api::refusal::Refusal;
use crate::api::rowid::Rowid;
use crate::api::signed::Signed;

pub async fn post(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let project = path?.0.project();
    let request: PresenceRequest = signed.json()?;
    app::role(&*app.database()?, project, signed.user)?;
    app.presence()
        .set(project, signed.user, request, app::now())?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<Json<Vec<Presence>>, Refusal> {
    let project = path?.0.project();
    app::role(&*app.database()?, project, signed.user)?;
    Ok(Json(app.presence().list(project, app::now())?))
}
