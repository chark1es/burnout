use crate::{
    App, auth,
    error::{Error, Result},
};
use axum::{
    body::{Bytes, to_bytes},
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use burnout_api::ErrorCode::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use subtle::ConstantTimeEq;
use tokio::sync::OwnedSemaphorePermit;

const MANIFEST: &str = "manifest.json";
const MAX_MANIFEST: usize = 64 * 1024;
const MAX_DOWNLOAD: usize = 24 * 1024 * 1024;

fn bundle(name: &str) -> bool {
    let Some(version) = name
        .strip_prefix("bundle-")
        .and_then(|s| s.strip_suffix(".zip"))
    else {
        return false;
    };
    let mut parts = version.split('.');
    parts.clone().count() == 3
        && parts.all(|part| {
            !part.is_empty() && part.len() <= 20 && part.bytes().all(|b| b.is_ascii_digit())
        })
}

fn missing() -> Error {
    Error(NotFound, "No such update.", None)
}

async fn check_rate(app: &App, peer: SocketAddr, headers: &HeaderMap, name: &str) -> Result<()> {
    if name != MANIFEST && !bundle(name) {
        return Err(missing());
    }
    let ip = auth::address(headers, peer.ip(), app.cfg.proxies)?;
    auth::rate(&app.db, "updates", &ip.to_string(), 120, 60).await
}

async fn slot(app: &App) -> Result<OwnedSemaphorePermit> {
    app.update_slots
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| Error::internal())
}

// Retain the permit until the last response buffer leaves the HTTP stack.
struct Download {
    bytes: Vec<u8>,
    _permit: OwnedSemaphorePermit,
}
impl AsRef<[u8]> for Download {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

pub async fn get(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    check_rate(&app, peer, &headers, &name).await?;
    let permit = slot(&app).await?;
    let (bytes, mime, cache): (Option<Vec<u8>>, _, _) = if name == MANIFEST {
        (
            sqlx::query_scalar("SELECT data FROM ui_manifest")
                .fetch_optional(&app.db)
                .await?,
            "application/json",
            "no-cache",
        )
    } else {
        (
            sqlx::query_scalar("SELECT data FROM bundles WHERE name=$1 AND data IS NOT NULL")
                .bind(name)
                .fetch_optional(&app.db)
                .await?,
            "application/zip",
            "public, max-age=31536000, immutable",
        )
    };
    let bytes = bytes.ok_or_else(missing)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, cache),
            (header::CONTENT_LENGTH, &bytes.len().to_string()),
        ],
        Bytes::from_owner(Download {
            bytes,
            _permit: permit,
        }),
    )
        .into_response())
}

#[derive(Deserialize)]
struct Manifest {
    bundle_url: String,
}

fn referenced_bundle(bytes: &[u8], headers: &HeaderMap) -> Option<String> {
    let manifest: Manifest = serde_json::from_slice(bytes).ok()?;
    let url = reqwest::Url::parse(&manifest.bundle_url).ok()?;
    let name = url.path().strip_prefix("/updates/")?;
    let host = headers.get(header::HOST)?.to_str().ok()?;
    (url.scheme() == "https"
        && url.authority().eq_ignore_ascii_case(host)
        && url.query().is_none()
        && url.fragment().is_none()
        && bundle(name))
    .then(|| name.to_owned())
}

pub async fn put(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    req: Request,
) -> Result<StatusCode> {
    let (parts, body) = req.into_parts();
    check_rate(&app, peer, &parts.headers, &name).await?;
    let expected = app.cfg.ota_token.as_ref().ok_or_else(missing)?;
    let token = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or_default();
    if !bool::from(Sha256::digest(token).ct_eq(&Sha256::digest(expected))) {
        return Ok(StatusCode::UNAUTHORIZED);
    }
    let _permit = slot(&app).await?;
    let manifest = name == MANIFEST;
    let limit = if manifest { MAX_MANIFEST } else { MAX_DOWNLOAD };
    let bytes = to_bytes(body, limit)
        .await
        .map_err(|_| Error(TooLarge, "Update too large.", None))?;
    if bytes.is_empty() {
        return Err(Error::invalid());
    }
    let mut tx = app.db.begin().await?;
    // Serialize publication and pruning across replicas without blocking public reads.
    sqlx::query("SELECT pg_advisory_xact_lock(1, 1)")
        .execute(&mut *tx)
        .await?;
    let written = if manifest {
        let bundle = referenced_bundle(&bytes, &parts.headers).ok_or_else(Error::invalid)?;
        sqlx::query(
            "INSERT INTO ui_manifest(bundle, data)
            SELECT name,$2 FROM bundles WHERE name=$1 AND data IS NOT NULL
            ON CONFLICT(singleton) DO UPDATE SET bundle=excluded.bundle, data=excluded.data",
        )
        .bind(bundle)
        .bind(&bytes[..])
        .execute(&mut *tx)
        .await?
    } else {
        // Enforce If-None-Match: * even if the publisher omits it.
        sqlx::query("INSERT INTO bundles(name, data) VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(name)
            .bind(&bytes[..])
            .execute(&mut *tx)
            .await?
    };
    if written.rows_affected() == 0 {
        return Ok(if manifest {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::PRECONDITION_FAILED
        });
    }
    sqlx::query(
        "UPDATE bundles SET data=NULL WHERE data IS NOT NULL
        AND name NOT IN (SELECT name FROM bundles ORDER BY uploaded DESC LIMIT 10)
        AND name NOT IN (SELECT bundle FROM ui_manifest)",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
