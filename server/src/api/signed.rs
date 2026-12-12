use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::header::AUTHORIZATION;
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderMap, StatusCode};
use rusqlite::OptionalExtension as _;
use serde::de::DeserializeOwned;
use tlumach_sync::authorization::PROTOCOL;
use tlumach_sync::signing;
use tlumach_sync::{Authorization, FileHash, HttpRequest, RefusalKind, UserId, VerifyError};

use crate::api::app::{self, App};
use crate::api::refusal::Refusal;

pub struct Signed {
    pub user: UserId,
    pub body_hash: FileHash,
    pub body: Bytes,
}

impl FromRequest<Arc<App>> for Signed {
    type Rejection = Refusal;

    async fn from_request(request: Request, app: &Arc<App>) -> Result<Self, Refusal> {
        let authorization = authorization(request.headers())?;
        let key_version = key_version(app, authorization.user)?;
        let signed = HttpRequest {
            method: request.method().as_str(),
            path_and_query: request
                .uri()
                .path_and_query()
                .map_or("/", PathAndQuery::as_str),
            unix_time: authorization.unix_time,
            body_hash: authorization.body_hash,
        };
        verify(app, &authorization, key_version, &signed)?;
        let body = Bytes::from_request(request, app)
            .await
            .map_err(|rejection| Refusal::new(rejection.status(), &rejection.body_text()))?;
        if FileHash::of(&body) != authorization.body_hash {
            return Err(Refusal::new(
                StatusCode::BAD_REQUEST,
                "the body's SHA-384 is not the signed one",
            ));
        }
        Ok(Self {
            user: authorization.user,
            body_hash: authorization.body_hash,
            body,
        })
    }
}

impl Signed {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Refusal> {
        serde_json::from_slice(&self.body).map_err(|error| Refusal::bad_request(&error))
    }
}

fn authorization(headers: &HeaderMap) -> Result<Authorization, Refusal> {
    let unsigned = || Refusal::new(StatusCode::UNAUTHORIZED, "the request is not signed");
    let authorization: Authorization = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(unsigned)?
        .parse()
        .map_err(|_| unsigned())?;
    if authorization.protocol != PROTOCOL {
        return Err(Refusal::of(
            StatusCode::BAD_REQUEST,
            RefusalKind::UpdateApp,
            &format!("the server speaks protocol {PROTOCOL}: update the app"),
        ));
    }
    Ok(authorization)
}

fn key_version(app: &App, user: UserId) -> Result<u32, Refusal> {
    let no_user = || {
        Refusal::of(
            StatusCode::UNAUTHORIZED,
            RefusalKind::UnknownUser,
            "no such user on this server: ask your Admin or a Lead for a connect key",
        )
    };
    let id = i64::try_from(user.0).map_err(|_| no_user())?;
    app.database()?
        .query_row("SELECT key_version FROM users WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?
        .ok_or_else(no_user)
}

fn verify(
    app: &App,
    authorization: &Authorization,
    key_version: u32,
    request: &HttpRequest<'_>,
) -> Result<(), Refusal> {
    let now = app::now().0 / 1000;
    let signs = |version: u32| {
        let key = app.user_key(authorization.user, version);
        signing::verify(&key, request, &authorization.signature, now)
    };
    let (kind, reason) = match signs(key_version) {
        Ok(()) => return Ok(()),
        Err(VerifyError::OutsideWindow) => (
            RefusalKind::ClockOff,
            "the request's time is more than 60 s off the server's: check the clock",
        ),
        Err(VerifyError::BadSignature) if (0..key_version).any(|old| signs(old).is_ok()) => (
            RefusalKind::KeyReplaced,
            "your key was replaced: paste the new connect key",
        ),
        Err(VerifyError::BadSignature) => {
            (RefusalKind::Other, "the request's signature does not match")
        }
    };
    Err(Refusal::of(StatusCode::UNAUTHORIZED, kind, reason))
}
