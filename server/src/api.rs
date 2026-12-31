pub mod app;
mod blobs;
mod changes;
mod me;
mod people;
mod presence;
mod presence_table;
mod projects;
mod refusal;
mod rowid;
mod signed;

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post, put};
use tokio::net::TcpListener;
use tokio::runtime::Builder;
use tower::limit::GlobalConcurrencyLimitLayer;

use crate::api::app::App;
use crate::data;

const CHANGES_LIMIT: usize = 32 << 20;
const BLOB_LIMIT: usize = 200 << 20;
const BLOB_REQUESTS: usize = 4;

pub fn serve(dir: &Path, listen: SocketAddr) -> Result<()> {
    let (connection, secret) = data::open(dir)?;
    let app = Arc::new(App::new(connection, secret, data::blobs(dir)));
    let router = Router::new()
        .route("/me", get(me::get))
        .route("/projects", post(projects::post))
        .route("/projects/{project}/members", post(people::add_member))
        .route(
            "/projects/{project}/members/{user}",
            put(people::change_role).delete(people::remove_member),
        )
        .route("/users/{user}", delete(people::remove_person))
        .route("/users/{user}/projects", get(people::projects))
        .route("/users/{user}/key", post(people::new_key))
        .route("/users/{user}/lead", put(people::set_lead))
        .route(
            "/projects/{project}/changes",
            get(changes::list)
                .post(changes::post)
                .layer(DefaultBodyLimit::max(CHANGES_LIMIT)),
        )
        .route(
            "/projects/{project}/presence",
            get(presence::list).post(presence::post),
        )
        .route(
            "/projects/{project}/blobs/{hash}",
            get(blobs::get).put(blobs::put).layer((
                GlobalConcurrencyLimitLayer::new(BLOB_REQUESTS),
                DefaultBodyLimit::max(BLOB_LIMIT),
            )),
        )
        .with_state(app);
    Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener = TcpListener::bind(listen).await?;
            eprintln!("listening on {listen}");
            axum::serve(listener, router).await?;
            Ok(())
        })
}
