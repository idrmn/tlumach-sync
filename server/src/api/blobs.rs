use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use tlumach_sync::role;
use tlumach_sync::{Action, FileHash, ProjectId};
use tokio::fs::{self, File};
use tokio_util::io::ReaderStream;

use crate::api::app::{self, App};
use crate::api::refusal::Refusal;
use crate::api::rowid::Rowid;
use crate::api::signed::Signed;

type BlobPath = Result<Path<(Rowid, String)>, PathRejection>;

pub async fn put(
    State(app): State<Arc<App>>,
    path: BlobPath,
    signed: Signed,
) -> Result<StatusCode, Refusal> {
    let (project, hash) = blob(path?)?;
    let role = app::role(&*app.database()?, project, signed.user)?;
    if !role::allowed(role, Action::ManageDocuments) {
        return Err(Refusal::new(
            StatusCode::FORBIDDEN,
            "your role does not allow adding files",
        ));
    }
    if signed.body_hash != hash {
        return Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "the body's SHA-256 is not the one in the path",
        ));
    }
    let file = stored_file(&app, project, hash);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).await?;
    }
    // Two uploads of one original must not write into one partial file.
    let suffix = getrandom::u64().map_err(|error| Refusal::internal(&error))?;
    let partial = file.with_extension(format!("{suffix:016x}.part"));
    let stored = async {
        fs::write(&partial, &signed.body).await?;
        fs::rename(&partial, &file).await
    }
    .await;
    if let Err(error) = stored {
        let _ = fs::remove_file(&partial).await;
        return Err(error.into());
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn get(
    State(app): State<Arc<App>>,
    path: BlobPath,
    signed: Signed,
) -> Result<Response, Refusal> {
    let (project, hash) = blob(path?)?;
    app::role(&*app.database()?, project, signed.user)?;
    let file = File::open(stored_file(&app, project, hash))
        .await
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => Refusal::new(StatusCode::NOT_FOUND, "no such original"),
            _ => Refusal::from(error),
        })?;
    let length = file.metadata().await?.len();
    let headers = [
        (
            CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        ),
        (CONTENT_LENGTH, HeaderValue::from(length)),
    ];
    Ok((headers, Body::from_stream(ReaderStream::new(file))).into_response())
}

fn blob(Path((project, hash)): Path<(Rowid, String)>) -> Result<(ProjectId, FileHash), Refusal> {
    Ok((
        project.project(),
        hash.parse().map_err(|error| Refusal::bad_request(&error))?,
    ))
}

fn stored_file(app: &App, project: ProjectId, hash: FileHash) -> PathBuf {
    app.blobs()
        .join(project.0.to_string())
        .join(hash.to_string())
}
