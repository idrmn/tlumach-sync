use std::error::Error;
use std::fmt;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use rusqlite::{Connection, OptionalExtension as _, Transaction, TransactionBehavior};
use tlumach_sync::connect_key;
use tlumach_sync::role;
use tlumach_sync::signing;
use tlumach_sync::{
    ConnectKey, MemberRequest, ProjectId, ProjectRequest, Role, ServerSecret, UserId,
};

use crate::column;
use crate::data;

#[derive(Debug)]
pub enum Refused {
    Gone(String),
    Forbidden(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone(reason) | Self::Forbidden(reason) => f.write_str(reason),
        }
    }
}

impl Error for Refused {}

pub fn init(dir: &Path, public_host: &str, admin: &str) -> Result<()> {
    if !connect_key::is_host(public_host) {
        bail!("{public_host} is not a host name with an optional port");
    }
    let admin = admin.trim();
    if admin.is_empty() {
        bail!("--admin needs a name");
    }
    data::create(dir, public_host)?;
    let (connection, secret) = data::open(dir)?;
    let user = insert_person(&connection, admin, Some(Role::Admin))?;
    let key = connect_key(&connection, &secret, user, 0)?;
    println!(
        "created {}\n\nThe connect key of {admin}, the Admin, shown only now:\n{}",
        dir.display(),
        key.to_secret_line()
    );
    Ok(())
}

pub fn print_new_key(dir: &Path, name: &str) -> Result<()> {
    let (connection, secret) = data::open(dir)?;
    let user = person_named(&connection, name.trim())?
        .with_context(|| format!("nobody named {name} is on the server"))?;
    let key = new_key(&connection, &secret, user)?;
    println!(
        "The new connect key of {name}, shown only now; the old one no longer works:\n{}",
        key.to_secret_line()
    );
    Ok(())
}

pub fn insert_person(connection: &Connection, name: &str, role: Option<Role>) -> Result<UserId> {
    connection
        .execute(
            "INSERT INTO users (name, role, key_version) VALUES (?1, ?2, 0)",
            (name, server_role_text(role)),
        )
        .with_context(|| format!("cannot add {name}: is the name taken?"))?;
    let id = u64::try_from(connection.last_insert_rowid()).context("negative user id")?;
    Ok(UserId(id))
}

pub fn person_named(connection: &Connection, name: &str) -> Result<Option<UserId>> {
    Ok(connection
        .query_row("SELECT id FROM users WHERE name = ?1", [name], |row| {
            Ok(UserId(row.get(0)?))
        })
        .optional()?)
}

pub fn server_role(connection: &Connection, user: UserId) -> Result<Option<Role>> {
    let text: Option<String> = connection
        .query_row("SELECT role FROM users WHERE id = ?1", [user.0], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(match text.as_deref() {
        None | Some("member") => None,
        Some(text) => Some(text.parse()?),
    })
}

pub fn make_lead(connection: &Connection, user: UserId) -> Result<()> {
    connection.execute(
        "UPDATE users SET role = 'lead' WHERE id = ?1 AND role = 'member'",
        [user.0],
    )?;
    leave_projects(connection, user)
}

fn leave_projects(connection: &Connection, user: UserId) -> Result<()> {
    connection.execute("DELETE FROM members WHERE user_id = ?1", [user.0])?;
    Ok(())
}

pub fn insert_project(
    connection: &Connection,
    name: &str,
    source: &str,
    target: &str,
) -> Result<ProjectId> {
    connection
        .execute(
            "INSERT INTO projects (name, source_language, target_language)
             VALUES (?1, ?2, ?3)",
            (name, source, target),
        )
        .with_context(|| format!("cannot add {name}: is the name taken?"))?;
    let id = u64::try_from(connection.last_insert_rowid()).context("negative project id")?;
    Ok(ProjectId(id))
}

pub fn project_request(name: &str, source: &str, target: &str) -> Option<ProjectRequest> {
    let field = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    Some(ProjectRequest {
        name: field(name)?,
        source_language: field(source)?,
        target_language: field(target)?,
    })
}

pub fn create_project(
    connection: &Connection,
    request: &ProjectRequest,
) -> Result<Option<ProjectId>> {
    let transaction = immediate(connection)?;
    let taken = transaction
        .query_row(
            "SELECT 1 FROM projects WHERE name = ?1",
            [&request.name],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if taken {
        return Ok(None);
    }
    let project = insert_project(
        &transaction,
        &request.name,
        &request.source_language,
        &request.target_language,
    )?;
    transaction.commit()?;
    Ok(Some(project))
}

pub fn set_member(
    connection: &Connection,
    project: ProjectId,
    user: UserId,
    role: Role,
) -> Result<()> {
    connection.execute(
        "INSERT INTO members (project_id, user_id, role)
         SELECT ?1, id, ?3 FROM users WHERE id = ?2 AND role = 'member'
         ON CONFLICT DO UPDATE SET role = excluded.role",
        (project.0, user.0, role.to_string()),
    )?;
    Ok(())
}

/// Gives the current key: inviting someone must not break the key they use.
pub fn add_member(
    connection: &Connection,
    secret: &ServerSecret,
    project: ProjectId,
    request: &MemberRequest,
    by: Role,
) -> Result<ConnectKey> {
    let name = request.name.trim();
    let transaction = immediate(connection)?;
    project_name(&transaction, project)?;
    let user = match person_named(&transaction, name)? {
        Some(user) => user,
        None => insert_person(&transaction, name, None)?,
    };
    require_below(&transaction, by, user, Some(request.role))?;
    transaction.execute(
        "INSERT INTO members (project_id, user_id, role)
         SELECT ?1, id, ?3 FROM users WHERE id = ?2 AND role = 'member'
         ON CONFLICT DO NOTHING",
        (project.0, user.0, request.role.to_string()),
    )?;
    let key = current_key(&transaction, secret, user)?;
    transaction.commit()?;
    Ok(key)
}

pub fn change_role(
    connection: &Connection,
    project: ProjectId,
    user: UserId,
    role: Role,
    by: Role,
) -> Result<()> {
    let transaction = immediate(connection)?;
    require_member(&transaction, project, user)?;
    require_below(&transaction, by, user, Some(role))?;
    set_member(&transaction, project, user, role)?;
    Ok(transaction.commit()?)
}

pub fn remove_member(
    connection: &Connection,
    project: ProjectId,
    user: UserId,
    by: Role,
) -> Result<()> {
    let transaction = immediate(connection)?;
    require_member(&transaction, project, user)?;
    require_below(&transaction, by, user, None)?;
    transaction.execute(
        "DELETE FROM members WHERE project_id = ?1 AND user_id = ?2",
        (project.0, user.0),
    )?;
    Ok(transaction.commit()?)
}

pub fn give_key(
    connection: &Connection,
    secret: &ServerSecret,
    user: UserId,
    by: Role,
) -> Result<ConnectKey> {
    require_below(connection, by, user, None)?;
    new_key(connection, secret, user)
}

pub fn set_lead(connection: &Connection, user: UserId, lead: bool, by: Role) -> Result<()> {
    if by != Role::Admin {
        return Err(forbidden("only the Admin gives or takes Lead".to_owned()));
    }
    let role = lead.then_some(Role::Lead);
    let transaction = immediate(connection)?;
    require_below(&transaction, by, user, role)?;
    transaction.execute(
        "UPDATE users SET role = ?2 WHERE id = ?1",
        (user.0, server_role_text(role)),
    )?;
    if lead {
        leave_projects(&transaction, user)?;
    }
    Ok(transaction.commit()?)
}

pub fn remove_person(connection: &Connection, user: UserId, by: Role) -> Result<()> {
    let transaction = immediate(connection)?;
    require_below(&transaction, by, user, None)?;
    transaction.execute("DELETE FROM users WHERE id = ?1", [user.0])?;
    Ok(transaction.commit()?)
}

pub fn projects_of(connection: &Connection, user: UserId) -> Result<Vec<String>> {
    person_name(connection, user)?;
    let mut statement = connection.prepare(
        "SELECT projects.name FROM members JOIN projects ON projects.id = members.project_id
         WHERE members.user_id = ?1 ORDER BY projects.name",
    )?;
    let names = statement
        .query_map([user.0], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(names)
}

pub fn role_in(connection: &Connection, project: ProjectId, user: UserId) -> Result<Option<Role>> {
    Ok(connection
        .query_row(
            "SELECT role FROM access WHERE project_id = ?1 AND user_id = ?2",
            (project.0, user.0),
            |row| column::parsed(row, 0),
        )
        .optional()?)
}

fn require_below(
    connection: &Connection,
    by: Role,
    user: UserId,
    role: Option<Role>,
) -> Result<()> {
    let name = person_name(connection, user)?;
    let theirs = server_role(connection, user)?;
    if !role::manages(by, theirs) {
        return Err(forbidden(format!("{name}'s role is not below yours")));
    }
    if !role::may_give(by, theirs, role) {
        return Err(forbidden("you give only roles below your own".to_owned()));
    }
    Ok(())
}

fn new_key(connection: &Connection, secret: &ServerSecret, user: UserId) -> Result<ConnectKey> {
    let bump = "UPDATE users SET key_version = key_version + 1 WHERE id = ?1 RETURNING key_version";
    key_by(connection, secret, user, bump)
}

fn current_key(connection: &Connection, secret: &ServerSecret, user: UserId) -> Result<ConnectKey> {
    key_by(
        connection,
        secret,
        user,
        "SELECT key_version FROM users WHERE id = ?1",
    )
}

fn key_by(
    connection: &Connection,
    secret: &ServerSecret,
    user: UserId,
    key_version_sql: &str,
) -> Result<ConnectKey> {
    let key_version: u32 = connection
        .query_row(key_version_sql, [user.0], |row| row.get(0))
        .optional()?
        .ok_or_else(person_gone)?;
    connect_key(connection, secret, user, key_version)
}

fn server_role_text(role: Option<Role>) -> String {
    role.map_or_else(|| "member".to_owned(), |role| role.to_string())
}

/// A deferred transaction fails at once on upgrade to a write, ignoring `busy_timeout`.
fn immediate(connection: &Connection) -> Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(
        connection,
        TransactionBehavior::Immediate,
    )?)
}

fn connect_key(
    connection: &Connection,
    secret: &ServerSecret,
    user: UserId,
    key_version: u32,
) -> Result<ConnectKey> {
    let host: String =
        connection.query_row("SELECT public_host FROM server", [], |row| row.get(0))?;
    Ok(ConnectKey {
        host,
        user,
        key: signing::user_key(secret, user, key_version),
    })
}

fn require_member(connection: &Connection, project: ProjectId, user: UserId) -> Result<()> {
    let member = connection
        .query_row(
            "SELECT 1 FROM members WHERE project_id = ?1 AND user_id = ?2",
            (project.0, user.0),
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if member {
        return Ok(());
    }
    Err(Refused::Gone(format!(
        "the project {} no longer has {} as a member",
        project_name(connection, project)?,
        person_name(connection, user)?
    ))
    .into())
}

fn person_name(connection: &Connection, user: UserId) -> Result<String> {
    connection
        .query_row("SELECT name FROM users WHERE id = ?1", [user.0], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or_else(person_gone)
}

fn project_name(connection: &Connection, project: ProjectId) -> Result<String> {
    connection
        .query_row(
            "SELECT name FROM projects WHERE id = ?1",
            [project.0],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| Refused::Gone("this project is no longer on the server".to_owned()).into())
}

fn person_gone() -> anyhow::Error {
    Refused::Gone("this person is no longer on the server".to_owned()).into()
}

fn forbidden(reason: String) -> anyhow::Error {
    Refused::Forbidden(reason).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> (Connection, UserId, ProjectId) {
        let connection = data::in_memory("localhost:8080");
        insert_person(&connection, "Taras", Some(Role::Admin)).unwrap();
        let olena = insert_person(&connection, "Olena", None).unwrap();
        let project = insert_project(&connection, "Pillars", "en", "uk").unwrap();
        (connection, olena, project)
    }

    fn take_lead_back(connection: &Connection, user: UserId) {
        set_lead(connection, user, false, Role::Admin).unwrap();
    }

    #[test]
    fn taking_lead_back_brings_no_earlier_project_role_back() {
        let (connection, olena, project) = team();
        set_member(&connection, project, olena, Role::Editor).unwrap();
        set_lead(&connection, olena, true, Role::Admin).unwrap();
        take_lead_back(&connection, olena);
        assert_eq!(role_in(&connection, project, olena).unwrap(), None);
    }

    #[test]
    fn inviting_a_lead_keeps_no_project_role_for_later() {
        let (connection, olena, project) = team();
        make_lead(&connection, olena).unwrap();
        let invite = MemberRequest {
            name: "Olena".to_owned(),
            role: Role::Editor,
        };
        add_member(
            &connection,
            &ServerSecret([0; tlumach_sync::HMAC_BYTES]),
            project,
            &invite,
            Role::Admin,
        )
        .unwrap();
        take_lead_back(&connection, olena);
        assert_eq!(role_in(&connection, project, olena).unwrap(), None);
    }
}
