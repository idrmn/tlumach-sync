use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use tlumach_sync::{Action, ProjectRequest, SharedProject};

use crate::api::app::App;
use crate::api::me;
use crate::api::refusal::Refusal;
use crate::api::signed::Signed;
use crate::people;

pub async fn post(
    State(app): State<Arc<App>>,
    signed: Signed,
) -> Result<Json<SharedProject>, Refusal> {
    let (connection, _) = app.lead_database(signed.user, Action::CreateProjects)?;
    let asked: ProjectRequest = signed.json()?;
    let request =
        people::project_request(&asked.name, &asked.source_language, &asked.target_language)
            .ok_or_else(|| {
                Refusal::new(
                    StatusCode::BAD_REQUEST,
                    "a project needs a name and both languages",
                )
            })?;
    let project = people::create_project(&connection, &request)
        .map_err(|error| Refusal::internal(&error))?
        .ok_or_else(|| {
            Refusal::new(
                StatusCode::CONFLICT,
                &format!(
                    "a project named “{}” is already on the server",
                    request.name
                ),
            )
        })?;
    Ok(Json(me::shared(&connection, signed.user, project)?))
}
