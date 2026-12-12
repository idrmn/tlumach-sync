use std::fmt::Display;
use std::io;

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tlumach_sync::RefusalKind;

use crate::people::Refused;

#[derive(Debug)]
pub struct Refusal {
    status: StatusCode,
    kind: RefusalKind,
    reason: String,
}

impl Refusal {
    pub fn new(status: StatusCode, reason: &str) -> Self {
        Self::of(status, RefusalKind::Other, reason)
    }

    pub fn of(status: StatusCode, kind: RefusalKind, reason: &str) -> Self {
        Self {
            status,
            kind,
            reason: reason.to_owned(),
        }
    }

    pub fn internal(cause: &dyn Display) -> Self {
        eprintln!("error: {cause}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "the server failed; its log says why",
        )
    }

    pub fn bad_request(problem: &dyn Display) -> Self {
        Self::new(StatusCode::BAD_REQUEST, &problem.to_string())
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let body = tlumach_sync::Refusal {
            kind: self.kind,
            error: self.reason,
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<rusqlite::Error> for Refusal {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(&error)
    }
}

impl From<anyhow::Error> for Refusal {
    fn from(error: anyhow::Error) -> Self {
        match error.downcast_ref::<Refused>() {
            Some(Refused::Gone(reason)) => Self::new(StatusCode::NOT_FOUND, reason),
            Some(Refused::Forbidden(reason)) => Self::new(StatusCode::FORBIDDEN, reason),
            None => Self::internal(&format!("{error:#}")),
        }
    }
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        Self::internal(&error)
    }
}

impl From<PathRejection> for Refusal {
    fn from(rejection: PathRejection) -> Self {
        Self::new(rejection.status(), &rejection.body_text())
    }
}

impl From<QueryRejection> for Refusal {
    fn from(rejection: QueryRejection) -> Self {
        Self::new(rejection.status(), &rejection.body_text())
    }
}
