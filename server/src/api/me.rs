use std::sync::Arc;

use anyhow::Result;
use axum::Json;
use axum::extract::State;
use rusqlite::{Connection, Row};
use tlumach_sync::{Me, Member, ProjectId, SharedProject, UserId};

use crate::api::app::App;
use crate::api::refusal::Refusal;
use crate::api::signed::Signed;
use crate::column;
use crate::people;

pub async fn get(State(app): State<Arc<App>>, signed: Signed) -> Result<Json<Me>, Refusal> {
    Ok(Json(me(&*app.database()?, signed.user)?))
}

fn me(connection: &Connection, user: UserId) -> Result<Me> {
    let name = connection.query_row("SELECT name FROM users WHERE id = ?1", [user.0], |row| {
        row.get(0)
    })?;
    let projects = connection
        .prepare(&format!("{MY_PROJECTS} ORDER BY projects.name"))?
        .query_map([user.0], |row| shared_of(connection, row))?
        .collect::<rusqlite::Result<Vec<SharedProject>>>()?;
    Ok(Me {
        user,
        name,
        role: people::server_role(connection, user)?,
        projects,
    })
}

const MY_PROJECTS: &str = "
    SELECT projects.id, projects.name, source_language, target_language, access.role
    FROM access JOIN projects ON projects.id = access.project_id
    WHERE access.user_id = ?1";

pub(super) fn shared(
    connection: &Connection,
    user: UserId,
    project: ProjectId,
) -> rusqlite::Result<SharedProject> {
    connection.query_row(
        &format!("{MY_PROJECTS} AND projects.id = ?2"),
        (user.0, project.0),
        |row| shared_of(connection, row),
    )
}

fn shared_of(connection: &Connection, row: &Row<'_>) -> rusqlite::Result<SharedProject> {
    let id = ProjectId(row.get(0)?);
    Ok(SharedProject {
        id,
        name: row.get(1)?,
        source_language: row.get(2)?,
        target_language: row.get(3)?,
        role: column::parsed(row, 4)?,
        members: members(connection, id)?,
    })
}

fn members(connection: &Connection, project: ProjectId) -> rusqlite::Result<Vec<Member>> {
    let mut statement = connection.prepare(
        "SELECT users.id, users.name, access.role
         FROM access JOIN users ON users.id = access.user_id
         WHERE access.project_id = ?1 ORDER BY users.name",
    )?;
    statement
        .query_map([project.0], |row| {
            Ok(Member {
                user: UserId(row.get(0)?),
                name: row.get(1)?,
                role: column::parsed(row, 2)?,
            })
        })?
        .collect()
}
