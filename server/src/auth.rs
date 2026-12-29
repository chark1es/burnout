use crate::{
    App, Body,
    db::{self, Tx},
    entitlements,
    error::{Error, Result},
    nutrition,
};
use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::SaltString,
};
use axum::{
    Extension, Json,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use burnout_api::{ErrorCode::*, *};
use chrono::{DateTime, Utc};
use lettre::{AsyncTransport, Message};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

const COOKIE: &str = "__Host-burnout";
#[derive(Clone, Copy)]
pub struct Client {
    app: bool,
}
#[derive(Clone)]
pub struct Session {
    pub id: Uuid,
    digest: Vec<u8>,
    browser: bool,
}

fn digest(bytes: impl AsRef<[u8]>) -> Vec<u8> {
    Sha256::digest(bytes).to_vec()
}
fn random<const N: usize>() -> String {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn bucket(scope: &str, subject: &str) -> Vec<u8> {
    digest(format!("{scope}:{subject}"))
}
pub async fn rate(pool: &PgPool, scope: &str, subject: &str, max: i32, seconds: i32) -> Result<()> {
    let (hits, wait): (i32, i32) = sqlx::query_as(
        "INSERT INTO rate_limits AS r(bucket,hits,expires_at)
        VALUES ($1,1,now()+make_interval(secs=>$2::integer))
        ON CONFLICT(bucket) DO UPDATE SET
            hits=CASE WHEN r.expires_at<=now() THEN 1 ELSE least(r.hits+1,1000000) END,
            expires_at=CASE WHEN r.expires_at<=now() THEN excluded.expires_at ELSE r.expires_at END
        RETURNING hits,ceil(extract(epoch FROM expires_at-now()))::integer",
    )
    .bind(bucket(scope, subject))
    .bind(seconds)
    .fetch_one(pool)
    .await?;
    if hits > max {
        return Err(Error(
            RateLimited,
            "Too many requests. Try again later.",
            Some(wait.max(1) as u32),
        ));
    }
    Ok(())
}

fn address(headers: &HeaderMap, peer: IpAddr, proxies: usize) -> Result<IpAddr> {
    if proxies == 0 {
        return Ok(peer.to_canonical());
    }
    headers
        .get_all("x-forwarded-for")
        .iter()
        .rev()
        .flat_map(|h| h.to_str().unwrap_or("").rsplit(','))
        .nth(proxies - 1)
        .and_then(|ip| ip.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
        .ok_or_else(Error::invalid)
}

pub async fn client(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Result<Response> {
    let ip = address(req.headers(), peer.ip(), app.cfg.proxies)?;
    if let Some(version) = req.headers().get("x-burnout-version") {
        let version = version
            .to_str()
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or_else(Error::invalid)?;
        if version < CLIENT_VERSION && !req.uri().path().ends_with("/config") {
            return Err(Error(ClientOutdated, "Update the app to continue.", None));
        }
    }
    let native = match req
        .headers()
        .get(CLIENT_HEADER)
        .and_then(|v| v.to_str().ok())
    {
        Some(APP_CLIENT) => true,
        Some(WEB_CLIENT) => false,
        _ if req.uri().path().ends_with("/config") => false,
        None if req.headers().contains_key(header::AUTHORIZATION)
            && !req.uri().path().ends_with("/login")
            && !req.uri().path().ends_with("/register") =>
        {
            true
        }
        _ => return Err(Error(Forbidden, "The client header is required.", None)),
    };
    rate(&app.db, "ip", &ip.to_string(), 1200, 60).await?;
    if req.uri().path().contains("/auth/") || req.method() == axum::http::Method::DELETE {
        rate(&app.db, "auth-ip", &ip.to_string(), 100, 900).await?;
    }
    req.extensions_mut().insert(Client { app: native });
    Ok(next.run(req).await)
}

fn cookie(token: &str) -> String {
    let max = if token.is_empty() { 0 } else { 2592000 };
    format!("{COOKIE}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={max}")
}
fn set_cookie(res: &mut Response, token: &str) {
    res.headers_mut()
        .insert(header::SET_COOKIE, cookie(token).parse().unwrap());
}
pub async fn authenticate(
    State(app): State<App>,
    Extension(client): Extension<Client>,
    mut req: Request,
    next: Next,
) -> Result<Response> {
    let token = if client.app {
        req.headers()
            .get(header::AUTHORIZATION)
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
    } else {
        req.headers()
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|s| s.split(';'))
            .filter_map(|s| s.trim().split_once('='))
            .find(|(name, _)| *name == COOKIE)
            .map(|(_, v)| v)
    }
    .filter(|s| {
        s.len() == 43
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
    .ok_or_else(Error::signed_out)?
    .to_owned();
    let digest = digest(&token);
    let id: Option<Uuid> = sqlx::query_scalar("SELECT account_for_session($1)")
        .bind(&digest)
        .fetch_one(&app.db)
        .await?;
    let id = id.ok_or_else(Error::signed_out)?;
    rate(&app.db, "user", &id.to_string(), 600, 60).await?;
    // Bound in-flight large payloads before axum buffers or deserializes them.
    let _slot = if req.uri().path().ends_with("/sync") {
        Some(
            app.sync_slots
                .acquire()
                .await
                .map_err(|_| Error::internal())?,
        )
    } else if req.uri().path().ends_with("/estimate") {
        Some(
            app.estimate_slots
                .acquire()
                .await
                .map_err(|_| Error::internal())?,
        )
    } else {
        None
    };
    req.extensions_mut().insert(Session {
        id,
        digest,
        browser: !client.app,
    });
    let mut res = next.run(req).await;
    if !client.app
        && !res.headers().contains_key(header::SET_COOKIE)
        && res.status() != StatusCode::UNAUTHORIZED
    {
        set_cookie(&mut res, &token)
    }
    Ok(res)
}

pub fn normalize(email: &str) -> Option<String> {
    let email = email.trim().to_lowercase();
    let address = email.parse::<lettre::Address>().ok()?;
    (email.len() <= 254
        && email.is_ascii()
        && address.domain().contains('.')
        && address.user().len() <= 64)
        .then_some(email)
}

fn strong(password: &str) -> Result<()> {
    let common = [
        "password",
        "1234567890",
        "qwerty",
        "letmein",
        "welcome",
        "administrator",
        "iloveyou",
        "changeme",
        "abc123",
        "burnout",
        "trustno1",
        "football",
        "monkey",
        "dragon",
    ];
    let lower = password.trim().to_lowercase();
    if password.len() > 256
        || password.trim().chars().count() < 10
        || lower.chars().all(|c| lower.starts_with(c))
        || common.iter().any(|word| {
            lower.starts_with(word) && lower[word.len()..].chars().all(|c| !c.is_alphabetic())
        })
    {
        return Err(Error(
            WeakPassword,
            "Choose a less common password with at least 10 characters and at most 256 bytes.",
            None,
        ));
    }
    Ok(())
}
fn argon() -> Argon2<'static> {
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(32768, 3, 1, None).unwrap(),
    )
}
pub async fn hash(cpu: Arc<Semaphore>, password: String) -> Result<String> {
    let permit = cpu.acquire_owned().await.map_err(|_| Error::internal())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        argon()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|_| Error::internal())
    })
    .await
    .map_err(|_| Error::internal())?
}
fn bad() -> Error {
    Error(BadCredentials, "The email or password is incorrect.", None)
}
async fn verify(app: &App, id: Option<Uuid>, password: String) -> Result<(Uuid, Tx)> {
    let candidate = id.unwrap_or_else(Uuid::nil);
    let mut tx = db::scoped(&app.db, candidate).await?;
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM accounts WHERE user_id=$1")
            .bind(candidate)
            .fetch_optional(&mut *tx)
            .await?;
    tx.commit().await?;
    let phc = stored.unwrap_or_else(|| app.dummy.clone());
    let original = phc.clone();
    let permit = app
        .cpu
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| Error::internal())?;
    let valid = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        PasswordHash::new(&phc)
            .is_ok_and(|h| argon().verify_password(password.as_bytes(), &h).is_ok())
    })
    .await
    .map_err(|_| Error::internal())?;
    if !valid || id.is_none() {
        return Err(bad());
    }
    // Recheck under the account lock. A simultaneous reset cannot leave a
    // new session authenticated with an old password.
    let mut tx = db::scoped(&app.db, candidate).await?;
    let current: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM accounts WHERE user_id=$1 FOR UPDATE")
            .bind(candidate)
            .fetch_optional(&mut *tx)
            .await?;
    if current.as_ref() != Some(&original) {
        return Err(bad());
    }
    Ok((candidate, tx))
}
async fn user(tx: &mut Tx, id: Uuid) -> Result<User> {
    let (email, created): (String, DateTime<Utc>) =
        sqlx::query_as("SELECT email,created_at FROM accounts WHERE user_id=$1")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(Error::signed_out)?;
    Ok(User {
        id: id.to_string(),
        email,
        created_at: created.to_rfc3339(),
    })
}
async fn issue(mut tx: Tx, id: Uuid, client: Client) -> Result<Response> {
    let token = random::<32>();
    sqlx::query("INSERT INTO sessions(user_id,digest) VALUES($1,$2)")
        .bind(id)
        .bind(digest(&token))
        .execute(&mut *tx)
        .await?;
    let user = user(&mut tx, id).await?;
    tx.commit().await?;
    let mut res = Json(AuthResponse {
        user,
        token: client.app.then(|| token.clone()),
    })
    .into_response();
    if !client.app {
        set_cookie(&mut res, &token)
    }
    Ok(res)
}
async fn credentials(app: &App, body: &AuthRequest) -> Result<String> {
    if body.device.len() > 200 || body.password.len() > 256 {
        return Err(Error::invalid());
    }
    let email = normalize(&body.email).ok_or_else(Error::invalid)?;
    rate(&app.db, "signin", &email, 15, 900).await?;
    Ok(email)
}
pub async fn register(
    State(app): State<App>,
    Extension(client): Extension<Client>,
    Body(body): Body<AuthRequest>,
) -> Result<Response> {
    let email = credentials(&app, &body).await?;
    strong(&body.password)?;
    let password = hash(app.cpu.clone(), body.password).await?;
    let id = Uuid::new_v4();
    let mut tx = db::scoped(&app.db, id).await?;
    let created=sqlx::query("INSERT INTO accounts(user_id,email,password_hash) VALUES($1,$2,$3) ON CONFLICT(email) DO NOTHING")
        .bind(id).bind(email).bind(password).execute(&mut *tx).await?;
    if created.rows_affected() == 0 {
        return Err(Error(EmailTaken, "This email is already registered.", None));
    }
    issue(tx, id, client).await
}
pub async fn login(
    State(app): State<App>,
    Extension(client): Extension<Client>,
    Body(body): Body<AuthRequest>,
) -> Result<Response> {
    let email = credentials(&app, &body).await?;
    let id = db::lookup(&app.db, &email).await?;
    let (id, tx) = verify(&app, id, body.password).await?;
    issue(tx, id, client).await
}
pub async fn me(State(app): State<App>, Extension(s): Extension<Session>) -> Result<Json<Me>> {
    let mut tx = db::scoped(&app.db, s.id).await?;
    let response = Me {
        user: user(&mut tx, s.id).await?,
        entitlements: entitlements::active(&mut tx, s.id).await?,
        estimates: nutrition::usage(&mut tx, s.id, app.cfg.limit).await?,
    };
    tx.commit().await?;
    Ok(Json(response))
}
fn cleared(s: &Session) -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    if s.browser {
        set_cookie(&mut res, "")
    }
    res
}
async fn end(app: App, s: Session, all: bool) -> Result<Response> {
    let mut tx = db::scoped(&app.db, s.id).await?;
    db::lock(&mut tx, s.id).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND ($2 OR digest=$3)")
        .bind(s.id)
        .bind(all)
        .bind(&s.digest)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(cleared(&s))
}
pub async fn logout(State(app): State<App>, Extension(s): Extension<Session>) -> Result<Response> {
    end(app, s, false).await
}
pub async fn logout_all(
    State(app): State<App>,
    Extension(s): Extension<Session>,
) -> Result<Response> {
    end(app, s, true).await
}
async fn replace(
    mut tx: Tx,
    id: Uuid,
    password: String,
    keep: Option<Vec<u8>>,
) -> Result<StatusCode> {
    sqlx::query("UPDATE accounts SET password_hash=$1 WHERE user_id=$2")
        .bind(password)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND digest IS DISTINCT FROM $2")
        .bind(id)
        .bind(keep)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM resets WHERE user_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn password(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(body): Body<ChangePassword>,
) -> Result<StatusCode> {
    rate(&app.db, "password", &s.id.to_string(), 10, 900).await?;
    strong(&body.new)?;
    let password = hash(app.cpu.clone(), body.new).await?;
    let (_, tx) = verify(&app, Some(s.id), body.current).await?;
    replace(tx, s.id, password, Some(s.digest)).await
}
pub async fn delete(
    State(app): State<App>,
    Extension(s): Extension<Session>,
    Body(body): Body<DeleteAccount>,
) -> Result<Response> {
    let id = s.id.to_string();
    rate(&app.db, "password", &id, 10, 900).await?;
    let (_, mut tx) = verify(&app, Some(s.id), body.password).await?;
    let email = user(&mut tx, s.id).await?.email;
    sqlx::query("DELETE FROM accounts WHERE user_id=$1")
        .bind(s.id)
        .execute(&mut *tx)
        .await?;
    for (scope, key) in [
        ("password", &id),
        ("user", &id),
        ("signin", &email),
        ("reset", &email),
        ("confirm", &email),
        ("estimate", &id),
    ] {
        sqlx::query("DELETE FROM rate_limits WHERE bucket=$1")
            .bind(bucket(scope, key))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(cleared(&s))
}

fn smtp(app: &App) -> Result<&crate::config::Mail> {
    app.cfg.smtp.as_ref().ok_or(Error(
        ResetUnavailable,
        "Password reset is unavailable on this server.",
        None,
    ))
}
pub async fn request_reset(
    State(app): State<App>,
    Body(body): Body<ResetRequest>,
) -> Result<StatusCode> {
    smtp(&app)?;
    let email = normalize(&body.email).ok_or_else(Error::invalid)?;
    rate(&app.db, "reset", &email, 3, 900).await?;
    let permit = app.mail.clone().try_acquire_owned().map_err(|_| {
        Error(
            ResetUnavailable,
            "Mail delivery is busy. Try again later.",
            None,
        )
    })?;
    // Delivery and account lookup both happen after the generic response.
    tokio::spawn(async move {
        let _permit = permit;
        if send_code(&app, &email).await.is_err() {
            tracing::warn!("reset delivery failed");
        }
    });
    Ok(StatusCode::ACCEPTED)
}
async fn send_code(app: &App, email: &str) -> Result<()> {
    let Some(id) = db::lookup(&app.db, email).await? else {
        return Ok(());
    };
    // Use uppercase letters and digits that are easy to distinguish on a phone.
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    let code: String = bytes
        .iter()
        .map(|b| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[(b & 31) as usize] as char)
        .collect();
    let mut tx = db::scoped(&app.db, id).await?;
    db::lock(&mut tx, id).await?;
    sqlx::query(
        "INSERT INTO resets(user_id,digest,expires_at) VALUES($1,$2,now()+interval '15 minutes')
        ON CONFLICT(user_id) DO UPDATE SET digest=excluded.digest,expires_at=excluded.expires_at",
    )
    .bind(id)
    .bind(digest(&code))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let smtp = smtp(app)?;
    let msg=Message::builder().from(smtp.from.clone()).to(email.parse().map_err(|_|Error::invalid())?)
        .subject("Burnout password reset").body(format!("Your reset code is {code}\nIt expires in 15 minutes. If you did not request this, ignore this email.")).map_err(|_|Error::internal())?;
    smtp.transport
        .send(msg)
        .await
        .map_err(|_| Error::internal())?;
    Ok(())
}
pub async fn confirm_reset(
    State(app): State<App>,
    Body(body): Body<ResetConfirm>,
) -> Result<StatusCode> {
    smtp(&app)?;
    let email = normalize(&body.email).ok_or_else(Error::invalid)?;
    rate(&app.db, "confirm", &email, 8, 900).await?;
    strong(&body.new)?;
    let password = hash(app.cpu.clone(), body.new).await?;
    let invalid = || Error(InvalidCode, "This code is invalid or has expired.", None);
    let id = db::lookup(&app.db, &email).await?.ok_or_else(invalid)?;
    let mut tx = db::scoped(&app.db, id).await?;
    db::lock(&mut tx, id).await?;
    let used =
        sqlx::query("DELETE FROM resets WHERE user_id=$1 AND digest=$2 AND expires_at>now()")
            .bind(id)
            .bind(digest(body.code.trim().to_ascii_uppercase()))
            .execute(&mut *tx)
            .await?;
    if used.rows_affected() == 0 {
        return Err(invalid());
    }
    replace(tx, id, password, None).await
}
