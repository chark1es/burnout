mod admin;
mod auth;
pub mod config;
pub mod db;
pub mod entitlements;
mod error;
pub mod fake;
mod mail;
mod nutrition;
mod sync;
mod updates;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, FromRequest, MatchedPath, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use burnout_api::{Config, ErrorCode};
use error::{Error, Result};
use serde::de::DeserializeOwned;
use sqlx::PgPool;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use uuid::Uuid;

#[derive(Clone)]
pub struct App(Arc<Shared>);

pub struct Shared {
    db: PgPool,
    cfg: config::Settings,
    client: reqwest::Client,
    cpu: Arc<Semaphore>,
    mail: Semaphore,
    update_slots: Arc<Semaphore>,
    sync_slots: Semaphore,
    estimate_slots: Semaphore,
    requests: AtomicU64,
    errors: AtomicU64,
}
impl std::ops::Deref for App {
    type Target = Arc<Shared>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl App {
    pub async fn new(db: PgPool, cfg: config::Settings) -> anyhow::Result<Self> {
        db::check_role(&db).await?;
        let cpu = Arc::new(Semaphore::new(2));
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(cfg.timeout)
            .build()?;
        Ok(Self(Arc::new(Shared {
            db,
            cfg,
            client,
            cpu,
            mail: Semaphore::new(8),
            update_slots: Arc::new(Semaphore::new(2)),
            sync_slots: Semaphore::new(4),
            estimate_slots: Semaphore::new(16),
            requests: AtomicU64::new(0),
            errors: AtomicU64::new(0),
        })))
    }
    pub fn router(&self) -> Router {
        let protected = Router::new()
            .route("/auth/logout", post(auth::logout))
            .route("/auth/logout-all", post(auth::logout_all))
            .route("/me/delete-code", post(auth::delete_code))
            .route("/me/name", post(auth::name))
            .route("/me", get(auth::me).delete(auth::delete))
            .route(
                "/sync",
                get(sync::pull)
                    .post(sync::push)
                    .layer(DefaultBodyLimit::max(8 * 1024 * 1024)),
            )
            .route(
                "/nutrition/estimate",
                post(nutrition::estimate).layer(DefaultBodyLimit::max(3 * 1024 * 1024)),
            )
            .route_layer(middleware::from_fn_with_state(
                self.clone(),
                auth::authenticate,
            ));
        let mut v1 = protected
            .route("/config", get(configuration))
            .route("/auth/code", post(auth::code))
            .route("/auth/verify", post(auth::verify))
            .route_layer(middleware::from_fn_with_state(self.clone(), auth::client));
        // Not behind the client check: these callers are not the app.
        if self.cfg.admin_token.is_some() {
            v1 = v1.merge(admin::router(self));
        }
        let mut router = Router::new().nest("/v1", v1);
        if self.cfg.ota_token.is_some() {
            router = router.route("/updates/{name}", get(updates::get).put(updates::put));
        }
        router
            .fallback(|| async { Error(ErrorCode::NotFound, "No such endpoint.", None) })
            .method_not_allowed_fallback(|| async {
                Error(
                    ErrorCode::MethodNotAllowed,
                    "Unsupported request method.",
                    None,
                )
            })
            .route("/healthz", get(|| async { StatusCode::OK }))
            .route(
                "/readyz",
                get(|State(app): State<App>| async move {
                    if db::ready(&app.db).await.is_ok() {
                        StatusCode::OK
                    } else {
                        StatusCode::SERVICE_UNAVAILABLE
                    }
                }),
            )
            .layer(DefaultBodyLimit::max(16384))
            .layer(middleware::from_fn_with_state(self.clone(), observe))
            .with_state(self.clone())
    }
    pub fn metrics(&self) -> Router {
        Router::new()
            .route(
                "/metrics",
                get(|State(app): State<App>| async move {
                    format!(
                        "burnout_requests_total {}\nburnout_server_errors_total {}\n",
                        app.requests.load(Ordering::Relaxed),
                        app.errors.load(Ordering::Relaxed)
                    )
                }),
            )
            .with_state(self.clone())
    }
}

async fn configuration(State(app): State<App>) -> Json<Config> {
    Json(Config {
        min_client: burnout_api::CLIENT_VERSION,
        sign_in: app.cfg.mail.is_some(),
        estimates: app.cfg.key.is_some(),
    })
}

async fn observe(State(app): State<App>, req: Request, next: Next) -> Response {
    let id = Uuid::new_v4().to_string();
    let path = req.extensions().get::<MatchedPath>().cloned();
    let start = Instant::now();
    let timeout = if req.uri().path().starts_with("/updates/") {
        Duration::from_secs(120)
    } else {
        app.cfg.timeout * 2 + Duration::from_secs(20)
    };
    let mut res = tokio::time::timeout(timeout, next.run(req))
        .await
        .unwrap_or_else(|_| Error(ErrorCode::Timeout, "Request timed out.", None).into_response());
    app.requests.fetch_add(1, Ordering::Relaxed);
    if res.status().is_server_error() {
        app.errors.fetch_add(1, Ordering::Relaxed);
    }
    tracing::info!(request_id=%id,route=path.as_ref().map_or("unknown",|p|p.as_str()),status=res.status().as_u16(),elapsed_ms=start.elapsed().as_millis() as u64);
    res.headers_mut()
        .insert("x-request-id", id.parse().unwrap());
    res.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    res
}

// Keep serde diagnostics (which can include submitted values) off the wire.
struct Body<T>(T);
impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Error;
    async fn from_request(req: Request, state: &S) -> Result<Self> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(value)| Body(value))
            .map_err(|e| {
                if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    Error(ErrorCode::TooLarge, "Request too large.", None)
                } else {
                    Error::invalid()
                }
            })
    }
}
