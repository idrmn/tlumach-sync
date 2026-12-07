use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use tlumach_sync::role;
use tlumach_sync::{Action, KeyAnswer, LeadRequest, MemberRequest, Role, RoleRequest};

use crate::api::app::App;
use crate::api::refusal::Refusal;
use crate::api::rowid::Rowid;
use crate::api::signed::Signed;
use crate::people;

pub async fn add_member(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<Json<KeyAnswer>, Refusal> {
    let project = path?.0.project();
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    let request: MemberRequest = signed.json()?;
    if request.name.trim().is_empty() {
        return Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "a person needs a name",
        ));
    }
    member_role(request.role)?;
    let key = people::add_member(&connection, app.secret(), project, &request, by)?;
    Ok(Json(KeyAnswer {
        key: key.to_secret_line(),
    }))
}

pub async fn change_role(
    State(app): State<Arc<App>>,
    path: Result<Path<(Rowid, Rowid)>, PathRejection>,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let (project, user) = path?.0;
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    let request: RoleRequest = signed.json()?;
    member_role(request.role)?;
    people::change_role(
        &connection,
        project.project(),
        user.user(),
        request.role,
        by,
    )?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_member(
    State(app): State<Arc<App>>,
    path: Result<Path<(Rowid, Rowid)>, PathRejection>,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let (project, user) = path?.0;
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    people::remove_member(&connection, project.project(), user.user(), by)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn projects(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<Json<Vec<String>>, Refusal> {
    let (connection, _) = app.lead_database(signed.user, Action::ManagePeople)?;
    let names = people::projects_of(&connection, path?.0.user())?;
    Ok(Json(names))
}

pub async fn new_key(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<Json<KeyAnswer>, Refusal> {
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    let key = people::give_key(&connection, app.secret(), path?.0.user(), by)?;
    Ok(Json(KeyAnswer {
        key: key.to_secret_line(),
    }))
}

pub async fn set_lead(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    let request: LeadRequest = signed.json()?;
    people::set_lead(&connection, path?.0.user(), request.lead, by)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_person(
    State(app): State<Arc<App>>,
    path: Result<Path<Rowid>, PathRejection>,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let (connection, by) = app.lead_database(signed.user, Action::ManagePeople)?;
    people::remove_person(&connection, path?.0.user(), by)?;
    Ok(StatusCode::NO_CONTENT)
}

fn member_role(role: Role) -> Result<(), Refusal> {
    if role::is_project_role(role) {
        Ok(())
    } else {
        Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "a project member is an Editor or a Translator",
        ))
    }
}
